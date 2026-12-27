// Alpedia の画面：頂点の色（陰影は焼き込み済み）× テクスチャ（2枚目は輪郭の線などを掛け合わせる）

struct Camera {
    view_proj: mat4x4<f32>,
    eye: vec4<f32>,       // xyz：目の位置（描く座標）、w：時刻（秒）
    fog: vec4<f32>,       // rgb：空気遠近の色（空の色）、a：1 m あたりの濃さ（0 で無し。画面の上の板は 0）
    sky: vec4<f32>,       // rgb：背景（空）の色、w：地平線が水平から下に見える分（sin）
    sun: vec4<f32>,       // xyz：太陽の位置（描く座標）、w：太陽の半径（0 なら昼夜なし：焼き込んだ陰影のまま）
    baked: vec4<f32>,     // xyz：頂点の色に焼き込んだ陰影の光の向き、w：焼き込んだ環境光の明るさ
    night: vec4<f32>,     // rgb：夜の明るさ、w：空に太陽を描く濃さ（水の中は 0）
    up: vec4<f32>,        // xyz：目の所の上、w：目の所の空気の濃さ（0〜1）
    balls: array<vec4<f32>, 4>, // 光をさえぎる天体：xyz 中心（描く座標）、w 半径（0 で無し）
};
@group(0) @binding(0) var<uniform> cam: Camera;

struct Model {
    model: mat4x4<f32>,
    tint: vec4<f32>,      // 色を掛ける（ノードの色）
    flags: vec4<f32>,     // x：2枚目のテクスチャを使う、y：テクスチャを使う、z：不透明さがこれ未満は描かない、w：この距離より遠いと不透明に（ガラス）
    extra: vec4<f32>,     // x：立体映像（ホログラム）の描き方（-1 で地形：頂点の不透明さが高さ m、-2 で水面：不透明さが水の深さ m、-3 で水中から見た水面、0.25 で 2 枚目のテクスチャが夜の窓明かり）、y：時刻、z：風で揺らす強さ（m。草木）、w：絵を流す速さ（滝）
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
    @location(4) dark: f32,           // 夜の度合い（窓明かり。0：昼、1：夜）
};

// 点 p から見た、太陽の向き s と天体のふちの間の角度（負なら隠れている）。core/world/sun.rs の sun_gap と同じ
fn sun_gap(p: vec3<f32>, s: vec3<f32>) -> f32 {
    var g = 3.14;
    for (var i = 0; i < 4; i++) {
        let b = cam.balls[i];
        if (b.w <= 0.0) {
            break;
        }
        let v = b.xyz - p;
        let d = max(length(v), 1e-3);
        g = min(g, acos(clamp(dot(v, s) / d, -1.0, 1.0)) - asin(min(b.w / d, 1.0)));
    }
    return g;
}

// 昼夜：頂点の色に焼き込んだ陰影（決まった向きの光）を、今の太陽の光に置き換える倍率。
// 法線の長さが 0：光る物・日の当たらない所（そのまま）、0〜1：その割合だけ、3：陰影を自分で付けた物（昼夜の明るさだけ）
fn relight(p: vec3<f32>, nrm: vec3<f32>) -> vec3<f32> {
    let l = length(nrm);
    if (cam.sun.w <= 0.0 || l < 0.01) {
        return vec3<f32>(1.0);
    }
    let s = normalize(cam.sun.xyz - p);
    let g = sun_gap(p, s);
    let day = smoothstep(-0.15, 0.12, g);
    if (l > 2.5 && mdl.extra.z <= 0.0) {
        return mix(cam.night.rgb, vec3<f32>(1.0), day);
    }
    let n = normalize((mdl.model * vec4<f32>(nrm, 0.0)).xyz);
    let amb = cam.baked.w;
    let old = amb + (1.0 - amb) * clamp(dot(n, cam.baked.xyz), 0.0, 1.0);
    // 日の出・日の入りの直射日光は赤い
    let direct = smoothstep(-0.02, 0.05, g);
    let red = mix(vec3<f32>(1.0, 0.62, 0.38), vec3<f32>(1.0), mix(1.0, smoothstep(0.02, 0.3, g), cam.up.w));
    let lit = mix(cam.night.rgb, vec3<f32>(amb), day) + red * ((1.0 - amb) * direct * clamp(dot(n, s), 0.0, 1.0));
    return mix(vec3<f32>(1.0), lit / old, min(l, 1.0));
}

// 2 枚目のテクスチャが夜の窓明かりか（X-99。4 m の壁の絵 8 枚分で 1 枚）
fn night_lights() -> bool {
    return mdl.extra.x > 0.1 && mdl.extra.x < 0.5;
}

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
    o.col = vec4<f32>(v.col * relight(wp, v.nrm), v.alpha) * mdl.tint;
    // 絵を流す（w：1 秒に何枚分。滝の水が下へ）
    o.uv = v.uv + vec2<f32>(0.0, fract(cam.eye.w * mdl.extra.w));
    o.raw = vec4<f32>(v.col, v.alpha);
    // 窓明かり（X-99）：日が沈むころから点く
    o.dark = 0.0;
    if (night_lights() && cam.sun.w > 0.0) {
        o.dark = 1.0 - smoothstep(-0.1, 0.06, sun_gap(wp, normalize(cam.sun.xyz - wp)));
    }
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
        if (cam.sun.w > 0.0 && d > 30000.0) {
            // 空の向こうの天体（月など）：空気の層は薄いので、かすまずに空の明るさに重なって見える（昼は白い月）
            let far = cam.sky.rgb + c.rgb * (vec3<f32>(1.0) - cam.sky.rgb);
            let near = mix(c.rgb, cam.fog.rgb, clamp(f, 0.0, 0.85));
            return vec4<f32>(mix(near, far, smoothstep(30000.0, 45000.0, d)), c.a);
        }
        return vec4<f32>(mix(c.rgb, cam.fog.rgb, clamp(f, 0.0, 0.85)), c.a);
    }
    return c;
}

// 背景（空）：画面を覆う三角形 1 枚（X-95）
struct SkyOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) ray: vec3<f32>,      // 目からの向き（描く座標。長さは 1 でない）
};

@vertex
fn vs_sky(@builtin(vertex_index) i: u32) -> SkyOut {
    var o: SkyOut;
    let q = vec2<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1));
    o.clip = vec4<f32>(q, 0.0, 1.0);
    // 行列の行（右・上・前。右と上は画角の倍率つき）から向きを戻す
    let m = cam.view_proj;
    let r = vec3<f32>(m[0].x, m[1].x, m[2].x);
    let u = vec3<f32>(m[0].y, m[1].y, m[2].y);
    let f = vec3<f32>(m[0].w, m[1].w, m[2].w);
    o.ray = f + r * (q.x / max(dot(r, r), 1e-9)) + u * (q.y / max(dot(u, u), 1e-9));
    return o;
}

@fragment
fn fs_sky(i: SkyOut) -> @location(0) vec4<f32> {
    var c = cam.sky.rgb;
    if (cam.sun.w > 0.0 && cam.night.w > 0.0) {
        let ray = normalize(i.ray);
        let v = cam.sun.xyz - cam.eye.xyz;
        let d = max(length(v), 1.0);
        let s = v / d;
        // 太陽との角度（弦の長さから。acos は小さい角度で粗くなる）
        let a = 2.0 * asin(min(length(ray - s) * 0.5, 1.0));
        let air = cam.up.w;
        let el = dot(cam.up.xyz, s) + cam.sky.w;
        // 朝焼け・夕焼け：太陽のある側の地平線の近く
        let band = exp(-abs(dot(ray, cam.up.xyz) + cam.sky.w) * 4.5);
        let side = 0.25 + 0.75 * pow(max(dot(ray, s), 0.0), 2.0);
        c = mix(c, vec3<f32>(0.95, 0.48, 0.22), exp(-el * el / 0.03) * band * side * air * 0.75);
        // 太陽のまわりの光と、太陽の円
        let rad = asin(min(cam.sun.w / d, 1.0));
        let low = smoothstep(0.0, 0.3, el);
        let tone = mix(vec3<f32>(1.0, 0.97, 0.88), mix(vec3<f32>(1.0, 0.62, 0.3), vec3<f32>(1.0, 0.96, 0.84), low), air);
        c = c + tone * (exp(-max(a - rad, 0.0) * 14.0) * (0.12 + 0.3 * air)) * cam.night.w;
        c = mix(c, tone * 1.05, (1.0 - smoothstep(rad * 0.94, rad * 1.03, a)) * cam.night.w);
    }
    return vec4<f32>(c, 1.0);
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
        if (night_lights()) {
            // 遠いと窓が 1 画素より小さくなり、暗い壁と混ざって沈むので、明るさを足す
            let k = 1.0 + 2.2 * smoothstep(250.0, 1800.0, length(i.wpos - cam.eye.xyz));
            c = vec4<f32>(max(c.rgb, min(textureSample(tex1, samp, i.uv / 8.0).rgb * k, vec3<f32>(1.0, 0.93, 0.8)) * i.dark), c.a);
        } else {
            c = c * textureSample(tex1, samp, i.uv);
        }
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
