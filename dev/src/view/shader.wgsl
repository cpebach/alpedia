// Alpedia の画面：頂点の色（陰影は焼き込み済み）× テクスチャ（2枚目は輪郭の線などを掛け合わせる）

struct Camera {
    view_proj: mat4x4<f32>,
    eye: vec4<f32>,       // xyz：目の位置（描く座標）、w：時刻（秒）
    fog: vec4<f32>,       // rgb：空気遠近の色（空の色）、a：1 m あたりの濃さ（0 で無し。画面の上の板は 0）
    sky: vec4<f32>,       // rgb：背景（空）の色
    pad1: vec4<f32>,
};
@group(0) @binding(0) var<uniform> cam: Camera;

struct Model {
    model: mat4x4<f32>,
    tint: vec4<f32>,      // 色を掛ける（ノードの色）
    flags: vec4<f32>,     // x：2枚目のテクスチャを使う、y：テクスチャを使う、z：不透明さがこれ未満は描かない、w：この距離より遠いと不透明に（ガラス）
    extra: vec4<f32>,     // x：立体映像（ホログラム）の描き方（-1 で地形：頂点の不透明さが高さ m、-2 で水面：不透明さが水の深さ m、-3 で水中から見た水面）、y：時刻、z：風で揺らす強さ（m。草木）、w：絵を流す速さ（滝）
};
@group(1) @binding(0) var<uniform> mdl: Model;

@group(2) @binding(0) var tex0: texture_2d<f32>;
@group(2) @binding(1) var tex1: texture_2d<f32>;
@group(2) @binding(2) var samp: sampler;

struct VIn {
    @location(0) pos: vec3<f32>,
    @location(1) nrm: vec3<f32>,
    @location(2) col: vec3<f32>,
    @location(3) alpha: f32,
    @location(4) uv: vec2<f32>,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) col: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) raw: vec4<f32>,      // 頂点の色そのまま（立体映像：縁の光り方・高さ・明るさの倍率・濃さ）
    @location(3) wpos: vec3<f32>,     // 描く座標の位置（空気遠近）
};

@vertex
fn vs_main(v: VIn) -> VOut {
    var o: VOut;
    var wp = (mdl.model * vec4<f32>(v.pos, 1.0)).xyz;
    if (mdl.extra.z > 0.0) {
        // 風：法線の長さ − 1 が揺れる割合（草木の板の上ほど大きい）。場所ごとに少しずらしたゆっくりした揺れ＋細かい揺れ
        let k = max(length(v.nrm) - 1.0, 0.0) * mdl.extra.z;
        let t = cam.eye.w;
        let ph = wp.x * 0.13 + wp.z * 0.11 + wp.y * 0.07;
        let sway = sin(t * 1.3 + ph) * 0.7 + sin(t * 3.1 + ph * 2.3) * 0.3;
        wp = wp + vec3<f32>(sway, 0.0, cos(t * 1.1 + ph * 1.3) * 0.6) * k;
    }
    o.clip = cam.view_proj * vec4<f32>(wp, 1.0);
    o.wpos = wp;
    o.col = vec4<f32>(v.col, v.alpha) * mdl.tint;
    // 絵を流す（w：1 秒に何枚分。滝の水が下へ）
    o.uv = v.uv + vec2<f32>(0.0, fract(cam.eye.w * mdl.extra.w));
    o.raw = vec4<f32>(v.col, v.alpha);
    return o;
}

fn hash1(n: f32) -> f32 {
    return fract(sin(n * 12.9898) * 43758.5453);
}

// 崖の地層（A-35）：(明るさの倍率, 錆び色の割合)。h：高さ（m）、j：地表に沿った横の位置（m）
fn strata(h: f32, j: f32) -> vec2<f32> {
    // 層の面は少しうねる
    let y = h + sin(j * 0.13) * 0.6 + sin(j * 0.031 + 1.7) * 2.0;
    // 層の厚さは 2〜5 m ほどで変わる
    let t = y / 3.2 + sin(y * 0.071) * 1.1;
    let k = floor(t);
    let f = t - k;
    let tone = 0.88 + 0.18 * hash1(k);
    let rust = step(0.78, hash1(k + 31.0));
    // 何枚かの層のまとまり（20 m ほど）ごとの色の違い
    let g = 0.9 + 0.16 * hash1(floor(y / 23.0) + 5.0);
    // 層の境の筋（濃さは層ごとに違う）
    let sd = 0.1 + 0.25 * hash1(k + 3.0);
    let seam = 1.0 - sd * (1.0 - smoothstep(0.0, 0.05, f));
    // 縦の割れ目（節理）：25 m ほどの高さのまとまりを通して続く長い筋。間隔 9〜17 m
    let gi = floor(y / 25.0);
    let jj = j / (9.0 + 8.0 * hash1(gi + 7.0)) + hash1(gi + 13.0) * 10.0;
    let crack = 1.0 - 0.22 * smoothstep(0.475, 0.5, abs(fract(jj) - 0.5));
    return vec2<f32>(tone * g * seam * crack, rust);
}

fn fog_of(c: vec4<f32>, wpos: vec3<f32>) -> vec4<f32> {
    if (cam.fog.a > 0.0) {
        let d = length(wpos - cam.eye.xyz);
        if (cam.fog.a > 0.01) {
            // 水の中（X-72）：近くは澄んで、細かい海底の終わる所より手前で水の色だけになる
            let k = d * cam.fog.a;
            return vec4<f32>(mix(c.rgb, cam.fog.rgb, 1.0 - exp(-k * k)), c.a);
        }
        let f = 1.0 - exp(-d * cam.fog.a);
        return vec4<f32>(mix(c.rgb, cam.fog.rgb, clamp(f, 0.0, 0.85)), c.a);
    }
    return c;
}

// 背景（空）：画面を覆う三角形 1 枚（X-95）
@vertex
fn vs_sky(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0.0, 1.0);
}

@fragment
fn fs_sky() -> @location(0) vec4<f32> {
    return vec4<f32>(cam.sky.rgb, 1.0);
}

@fragment
fn fs_main(i: VOut) -> @location(0) vec4<f32> {
    if (mdl.extra.x < -1.5) {
        // 水面（X-72）：頂点の不透明さは水の深さ（m）。目からの光が水の中を通る長さが長いほど底が見えない。
        // 海底の細かい格子の外（惑星の内側）が透けて見えないように、深い所・浅い角度で見る所は不透明になる
        let n = normalize(cross(dpdx(i.wpos), dpdy(i.wpos)));
        let e = normalize(cam.eye.xyz - i.wpos);
        var a = 0.62;
        if (mdl.extra.x > -2.5) {
            let path = max(i.raw.a, 0.0) / max(abs(dot(n, e)), 0.04);
            a = 1.0 - (1.0 - a) * exp(-path * 0.14);
        }
        return fog_of(vec4<f32>(i.col.rgb, a), i.wpos);
    }
    if (mdl.extra.x < -0.5) {
        // 地形（A-35）：急な所（崖）は高さに沿ってテクスチャを貼り（縦に引き伸ばさない）、地層の縞を描く。
        // 地表の格子は高さの格子なので、崖は 1 マスが縦に長い。頂点の色・テクスチャの座標をそのまま使うと伸びる
        let h = i.raw.a;
        let a = dpdx(i.wpos);
        let b = dpdy(i.wpos);
        let hx = dpdx(h);
        let hy = dpdy(h);
        let aa = dot(a, a);
        let bb = dot(b, b);
        let ab = dot(a, b);
        let det = max(aa * bb - ab * ab, 1e-12);
        let ga = (hx * bb - hy * ab) / det;
        let gb = (hy * aa - hx * ab) / det;
        let sl = clamp(length(ga * a + gb * b), 0.0, 1.0);          // 面の傾きの sin（高さの勾配の大きさ）
        let steep = smoothstep(0.72, 0.9, sl);
        let j = (i.uv.x + i.uv.y) * 4.0;
        var tex = vec3<f32>(1.0);
        if (mdl.flags.y > 0.5) {
            let flat = textureSample(tex0, samp, i.uv).rgb;
            // 崖：横は地表に沿って、縦は高さに沿って大きめに貼り、薄く混ぜる（地面の模様がレンガのように見えないように）
            let cliff = mix(vec3<f32>(1.0), textureSample(tex0, samp, vec2<f32>((i.uv.x + i.uv.y) * 0.37, h * 0.071)).rgb, 0.45);
            tex = mix(flat, cliff, steep);
        }
        var rgb = i.col.rgb * tex;
        let s = strata(h, j);
        let lum = dot(rgb, vec3<f32>(0.3, 0.59, 0.11));
        // 岩の色：赤・橙の岩（ウルル・峡谷・テプイの砂岩）は色を残し、緑などは灰色がかった岩の色に（A-36）
        let warm = clamp((rgb.r - rgb.g) * 5.0, 0.0, 1.0);
        let base = mix(vec3<f32>(1.06, 0.97, 0.85) * lum, rgb, warm * 0.85);
        let rock = base * mix(vec3<f32>(1.0), vec3<f32>(1.13, 0.88, 0.75), s.y * 0.7) * 1.08 * s.x;
        rgb = mix(rgb, rock, steep * 0.9);
        return fog_of(vec4<f32>(rgb, 1.0), i.wpos);
    }
    var t0 = vec4<f32>(1.0);
    if (mdl.flags.y > 0.5) {
        t0 = textureSample(tex0, samp, i.uv);
    }
    var c = i.col * t0;
    if (mdl.flags.x > 0.5) {
        c = c * textureSample(tex1, samp, i.uv);
    }
    if (mdl.extra.x > 0.5) {
        // 立体映像：単色・走査線・ちらつき・縁が光る（光の色はノードの色）
        if (t0.a < mdl.flags.z) {
            discard;
        }
        let lum = dot(t0.rgb, vec3<f32>(0.3, 0.59, 0.11)) * i.raw.b;
        let fres = i.raw.r;
        let vh = i.raw.g;
        let holo = i.raw.a;
        let time = mdl.extra.y;
        let scan = 0.6 + 0.4 * sin(vh * 260.0 - time * 12.0);
        let band = smoothstep(0.0, 0.04, fract(vh * 1.7 - time * 0.6)) * 0.25 + 0.75;
        let hc = mdl.tint.rgb * (0.1 + 0.4 * lum + 0.8 * fres) * scan * band;
        return vec4<f32>(hc * holo, holo * (0.3 + 0.4 * fres + 0.1 * scan));
    }
    if (mdl.flags.w > 0.0) {
        // ガラス：この距離より遠い所は不透明（中が見えない）。近づくと急に透ける（A-14・A-16）
        let dg = length(i.wpos - cam.eye.xyz);
        c = vec4<f32>(c.rgb, mix(c.a, 1.0, smoothstep(mdl.flags.w, mdl.flags.w + 0.3, dg)));
    }
    if (c.a < max(mdl.flags.z, 0.01)) {
        discard;
    }
    // 空気遠近：遠い物ほど空の色に（大気の濃さはカメラの所の空気で決める）
    return fog_of(c, i.wpos);
}
