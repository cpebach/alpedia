"""旅の動画の「再々放送版」の台本。ネムリは包みの中身を最後まで認めない。

    TRAVEL_SCRIPT=saisai python build.py voice …（手順は README）

台詞の書き方は rerun.py と同じ。長い台詞は「／」で字幕の頁を分け、頁の頭の {…} に飾りを書く（声は切れずに続く）。
  漢字《よみ》・｜漢字かな《よみ》 で読みを付ける。
  飾りの追加：pic=雑コラ（saisai_compose.PICS）　f=その頁からの表情　vx=big（大きな声）
台詞の調子：読点と三点リーダーを使わない。言い終わる前に次の言い訳が割り込む長い文のあとに、短い文を一つ落とす。

画面を撮らないカットは fn=（saisai_compose の絵を描く関数）。
"""
import re
from rerun import (M, CAST as CAST0, POSES as POSES0, YOMI as YOMI0, BODY as BODY0, E, RUN, at, cast, plus, S, P, PO, mv, act, st, tr, fe, em, PIL)

CAST = {**CAST0,
    "e": ("効果音さん（人力）", "Microsoft Ichiro", "pitch='+6%' range='+40%' rate='+4%'", None, (110, 90, 20)),
    "x": ("ネムリ（4人目）", "Microsoft Ayumi", "pitch='+22%' range='-50%' rate='+44%'", None, (90, 40, 160)),
    "A": ("", "Microsoft Haruka", "pitch='+26%' range='+30%' rate='+30%'", None, (210, 60, 120)),
    "Q": ("", "Microsoft Ichiro", "pitch='-24%' range='+10%' rate='+8%'", None, (120, 20, 20)),
}
CAST["d"] = (*CAST0["d"][:2], "pitch='-6%' range='-55%' rate='+38%'", *CAST0["d"][3:])
CAST["g"] = (*CAST0["g"][:2], "pitch='-26%' range='-60%' rate='+24%'", *CAST0["g"][3:])
CAST["m"] = (*CAST0["m"][:2], "pitch='-8%' range='-45%' rate='+16%'", *CAST0["m"][3:])
CAST["h"] = (*CAST0["h"][:2], "pitch='+40%' range='-90%' rate='+40%'", *CAST0["h"][3:])
CAST["c"] = (*CAST0["c"][:2], "pitch='+16%' range='-10%' rate='+44%'", *CAST0["c"][3:])
VOICE = {"n": ("Microsoft Ayumi", "pitch='+34%' range='-45%' rate='+46%'"), "k": ("Microsoft Haruka", "pitch='-2%' range='-45%' rate='+44%'")}

BODY = {**BODY0, "G": {"id": "nemuri", "scale": 36}, "H": {"id": "nekosa", "scale": 36}, "T": {"id": "nemuri", "scale": .18}, **{f"n{i}": "nemuri" for i in range(1, 10)}}
POSES = {**POSES0,
    "抱える": {"base": {"arm_r": [.15, -.75, .6], "fore_r": [-.75, .1, .65], "arm_l": [.15, -.75, .6], "fore_l": [-.75, .1, .65]}},
    "あばれる": {"base": {"arm_r": [.8, .6, .2], "fore_r": [.3, 1, .2], "arm_l": [.8, .6, .2], "fore_l": [.3, 1, .2]}, "osc": {"arm_r": [[0, .7, .3], 2.6, 0], "arm_l": [[0, .7, .3], 2.6, .5], "bob": [.03, 5.2, 0]}},
}

KANJI = r"[一-龥々ヶ0-9]+"


def ruby(s):
    """(字幕, 読み)"""
    r = re.sub(r"｜(.+?)《(.+?)》|(" + KANJI + r")《(.+?)》", lambda m: m[2] or m[4], s)
    d = re.sub(r"｜(.+?)《(.+?)》|(" + KANJI + r")《(.+?)》", lambda m: m[1] or m[3], s)
    return d, r.replace("*", "")


def opts(b, sep): return dict(x.strip().split("=", 1) for x in b.split(sep) if x.strip()) if b else {}


def L(txt):
    out = []
    for ln in txt.strip().splitlines():
        a, _, b = ln.strip().partition(" | ")
        w, f, s = a.split(" ", 2)
        pg = []
        for q in s.split("／"):
            m = re.match(r"\{(.*?)\}", q)
            d, r = ruby(q[m.end():] if m else q)
            pg.append((d, r, opts(m[1], ",") if m else {}))
        pg[0] = (*pg[0][:2], {**opts(b, " ; "), **pg[0][2]})
        o = {k: v for k, v in pg[0][2].items() if k in ("g", "dur")}
        out.append((w, f, "".join(p[0] for p in pg), "".join(p[1] for p in pg), {**o, "pages": pg}))
    return out


def c(id, make, txt, **k): return dict(id=id, make=make, lines=L(txt), **k)
def card(id, fn, txt, **k): return dict(id=id, make=None, fn=fn, lines=L(txt) if txt else [], **k)


def solo(id, fn, bgm, txt, **k):
    """アイキャッチ・CM：一つで一場面"""
    return dict(id=id, name="", chapter="", bgm=bgm, shots=[card(id, fn, txt, **k)])


HOLD = E("抱える")
AK = P("アキバ住宅地", to="東都", yaw=150)
Z = lambda p, yaw=180: at(p, yaw)  # 後ろにいる人。カットのたびに近くなる

SCENES = [
 dict(id="op", name="", chapter="", bgm="none", shots=[
  card("oa", "bars", "q normal しばらくお待ちください。 | se=beep ; g=.5", tail=.3),
  card("ob", "black", """
   q normal 前回の最後に再々放送はありませんとお伝えしましたが／あれは*予算がありません*という意味でありまして／その予算は今もありません。 | g=.2
   q normal やります。 | g=.5 ; se=don ; big=2""", tail=.4),
  dict(id="title", make=M["title"], lines=L("e normal ババーン。 | g=.3"), min=4.4, title=True, amb="city"),
 ]),

 dict(id="home", name="アキバ住宅地", chapter="1　アキバ住宅地", sub="三回目の出発です", bgm="walk", at="アキバ住宅地", shots=[
  c("h1", plus(M["h1"], n=at((-.6, 0, 2), 165, **HOLD), k=at((.7, 0, 2), 185), z=Z((4.6, 0, 30))), """
   n smug まず言っておきたいのだが前回やらないと言ったのは先生であって／私はむしろやると言った側なのに先生の言葉のほうが番組の公式見解になっていて／{f=normal}それはこの番組の実権を先生が握っているということではないかと考えていたら／{se=tin,f=sad}*朝*になっていた。
   k normal 寝て。
   n normal 寝たら負けだと思ったのだが何に負けるのかを考えているうちに四時《よじ》になり／{pic=clock}四時《よじ》というのは夜なのか朝なのかで自分と揉めているあいだに／{f=smile,pic=kome}手がひとりでに*米を研いで*
   k wow いま米《こめ》って言った。 | se=pon
   n wow 言ってない。／{f=smug}こめかみを揉んでいたと言ったのだ。
   k smug じゃあその*風呂敷包み*は何。 | se=pinpon ; pic=parcel ; n=でかい/弁当では
   n smug これは荷物であって荷物というのは運ばれているから荷物なのであり／置いてしまえばただの物なのだから中身《なかみ》を問うのは荷物に対して失礼だろう。／{f=normal,se=gan}弁当ではない。
   k normal 聞いてないことに答えたね。 | se=tukkomi ; n=自白RTA/三歳児""", amb="home"),
  c("h2", M["h3"], """
   k normal ところで予算の話なんだけど前回ぜんぶ撮り直したせいでお金がもう無くて／今回から効果音が*ありません*。
   n wow 効果音なしでどうやって場面を締めるんだ私の発言は半分くらい音で持っているのに。
   e normal ドン。 | g=.15 ; pic=hand
   n angry *人力*じゃないか！
   e normal ペシッ。 | n=本人がやってて草/時給いくら
   k smile 声だけなら無料だって言うから。
   n normal 無料より高いものはないと言うが無料なのだから無料のほうが安いに決まっていて／ことわざというのはだいたい金持ちが作っているのだ。
   e normal チーン。
   n sad 腹が立つほど間《ま》がいい。""", amb="home"),
 ]),
 solo("y1", "stone", "none", "A joy アルペディア。 | se=jingle", tail=.9),

 dict(id="st", name="アキバ住宅地", chapter="2　駅", sub="別人の人がいます", bgm="ride", at="アキバ住宅地", shots=[
  c("a1", plus(M["a1"], n=at((-5.45, 0, 0), 195, **HOLD), d=at((-3.7, 0, .7), 222), z=Z((-5.6, 0, 22))), """
   n smile ダバイだな。
   d normal 別人です。
   n smug まだ言うか。
   d normal いえ別人ですと一回言うごとに*別人手当*がつくのですが／本人だとばれると本人手当に切り替わりまして本人のほうが安いんですよ。／{f=wow}だから自分としては別人でいるしかないのですが最近は家に帰っても別人でして／{f=normal,se=e_tin}このあいだ母に*どちらさまですか*と聞かれました。
   n sad 重い。
   k sad 休んで。
   d normal 休むとその日は本人に戻るんですよ。 | n=制度が悪い/ダバイに休みを
   n normal 帝国に来い。
   d wow 給料は。 | g=.1
   n smug 鉄だ。 | se=e_don ; pic=iron
   d normal 別人です。""", amb="home"),
  c("cl", st(AK, (0, 2.0, -3.6), (0, .8, 5), lambda D: {**{f"n{i}": act(D, ((i - 5) * .95, 0, 3 + (i % 2) * 1.5), 180, **E(["くるっと回る", "ばんざい", "うさぎジャンプ"][i % 3])) for i in range(1, 10)}}, p2=(0, 1.8, -3.0)), """
   k wow 総統が多い！ | big=1 ; fx=zoom
   n normal 数え間違いだろう私は一人しかいないことで有名なのだし／現にこうして喋っているのが私なのだからほかの*九人*は私ではないのだが／{f=wow}あっちの私も同じことを言っているな。
   x normal おまえが偽物だ私は今朝《けさ》の四時《よじ》から米《こめ》を研いでいた。 | n=増えた/作画コスト
   n angry それは*私だ*！ | se=tukkomi ; big=1 ; fx=face
   k smug 研いだんだ。 | g=.25 ; se=tin
   n sad 研いではいない。 | n=草/自白二回目""", amb="home"),
 ]),
 solo("cm1", "cm_clone", "shop", """
   A joy 朝がつらいのは体《からだ》が一つしかないからでありまして／体《からだ》が九つあれば八つは寝ていられるという単純な引き算を／｜N財団《エヌざいだん》がついに商品にしました。
   A joy *クローン九体《きゅうたい》パック*！ | se=fanfare
   A normal 効果には個人差がありますが／{se=tin}そもそも個人に差がありません。
   Q normal 現状維持をあなたに。｜N財団《エヌざいだん》。 | se=kane""", tail=.6),

 dict(id="l76", name="アキバ住宅地 → 東都", chapter="3　窓側の問題", sub="スポンサーがつきました", bgm="ride", shots=[
  c("a7", M["a7"], """
   k joy いまのCMでお金が入ったから効果音が戻ったよ！ | se=fanfare
   n smile それは助かるな。／{se=moo}うん。／{se=boyon}うん？／{se=kane,f=wow}一音《いちおん》も合ってないぞ。
   k smile 千個まとめて買うと安いんだって。 | se=laugh
   n angry いま誰が笑った！ | se=doka ; fx=shake
   k normal 爆発だけ妙にいいやつだね。 | n=火薬の無駄/音圧""", spd=1, amb="train"),
  c("a6", lambda D: {**M["a6"](D), "when": {"train": 76, "dir": -1, "s": 2640}}, """
   n smug 窓側というのは景色を見る権利であると同時に景色から見られる義務でもあって／{t=考察その14　なぜ私は窓側なのか,se=pon}元首たる者が通路側に座れば海のほうが気を遣うのだから／私が窓側に座るのは希望ではなく*外交*だ。
   k normal 二人とも窓側だよ。
   n joy 外交が成立した。 | se=pinpon
   k smug でもこの星は半径が二十《にじゅっ》キロしかないから列車がまっすぐ走っているつもりでも／実際は地面のほうがずっと曲がって逃げていて／つまりわたしたちは百二十六《ひゃくにじゅうろっ》キロ走ると同じ席で同じ海《うみ》に見られるわけだけど／この説明でもう*七割*が寝ている。 | pic=globe
   n smile 寝てない。瞑想だ。 | se=tin ; n=寝てた
   k normal 包みは離さないんだね。
   n wow これは枕《まくら》だ。
   k angry さっき荷物って言った！ | se=tukkomi
   n smug 運んでいるときは荷物で寝ているときは枕《まくら》なのであって物の名前などというのは置き場所が決めるのだから／役職と同じだ。""", spd=1, amb="train_in"),
  c("a5", M["a5"], """
   n joy 見ろ先生あれがわが帝国の誇る新型車両だ！ | pic=trainface ; se=horn ; fx=zoom
   k wow 顔がある！
   n smug 正面から見て誰の列車か分からないと国民が不安になるだろう。
   k sad 分かったほうが不安だよ。 | se=gan ; n=全年齢で怒られるやつ/夢に出る""", spd=1, amb="train"),
 ]),
 solo("y2", "weather", "none", "A normal 明日は全国的に*ネムリ*でしょう。 | se=jingle2", tail=.7),

 dict(id="tokyo", name="東都", chapter="4　東都", sub="支持率が高い", bgm="chase", at="東都", shots=[
  c("g1", st(S(52, 1), (-150, 60, -150), (-10, 22, 0), lambda D: {"G": act(D, (-42, -3, -22), 226, floor=False, **E("あばれる"))}, p2=(-140, 52, -140)), """
   n joy 見ろ先生*支持率*がこんなに高い！ | se=doka ; big=1 ; vx=big ; fx=shake
   k angry それは*身長*！ | se=tukkomi ; big=1
   n smug 似たようなものだろうどちらも高いほど足もとが見えなくなるのだから。 | vx=big ; n=うまい/怪獣映画
   k wow うまいこと言いながら駅を踏まないで！
   n normal 踏んでいない。／{f=smug,se=boyon}駅のほうが足の下に来たのだ。 | vx=big""", amb="city"),
  c("g2", st(S(52, 1), (45, -3.1, -59.5), (47, 11.5, 0), lambda D: {"G": act(D, (44, -3, 34), 184, floor=False), "s": act(D, (45.6, -3, -55.2), 200, **E("指さす", 0, 30)), "k": act(D, (47.4, -3, -54.8), 195), "z": act(D, (43.2, -3, -46), 180)}, p2=(45.2, -3.1, -59.2)), """
   s wow 速報です巨大な総統が駅前に現れて通勤の足に影響が出ていますというか*足が影響*です！ | se=keiho ; pic=shinbun
   k normal 身長が三十六《さんじゅうろく》倍だと体重は三乗《さんじょう》で四万六千六百五十六《よんまんろくせんろっぴゃくごじゅうろく》倍になるのに／{se=pon,t=考察その15　なぜ総統は潰れないのか}足の裏の広さは二乗《にじょう》でしか増えないんだから理屈の上ではもう足から砕けているはずで／{f=wow}なんで立ててるの。
   n smug *気合い*だ。 | vx=big ; se=kane
   k sad 科学が負けた。 | se=gan
   s normal ところで総統のそのお弁当は何倍ですか。
   n wow 弁当ではない！ | vx=big ; se=doka ; fx=shake ; big=2 ; n=音圧で割れる窓/36倍の弁当""", amb="city"),
  c("g3", st(AK, (.2, .75, 0.1), (0, .34, 3), lambda D: {"T": act(D, (-.35, 0, 2.0), 170, **E("ばんざい")), "k": act(D, (.55, 0, 3.0), 190, **E("腕を組む"))}, p2=(.1, .7, .3)), """
   k normal 戻しすぎた。 | se=boyon ; g=.2
   n sad 支持率が。 | n=手乗り総統/かわいい""", at="調整中", amb="home"),
 ]),
 solo("cm2", "cm_line", "march", """
   Q normal 諸君。列はできているか。 | se=taiko
   Q normal 横入りは連盟の思想であり割り込みは堕落の第一歩であり／フォーク並びについては現在も*閣議で揉めている*。
   Q normal 並べ。／{se=don}待て。／{se=don}腹を減らせ。／{se=kane}そこに街ができる。
   A joy 帝国広報。*待ち時間省*。 | se=fanfare""", tail=.6),

 dict(id="mail", name="", chapter="", bgm="walk", shots=[
  card("ma", "letter", """
   A joy *お便りのコーナー*！ | se=jingle2
   k smile ラジオネーム別人さんから。
   d normal 毎日たのしく見ていますというか毎回出ているのですが／先日駅で働いていたら帝国の元首らしき人に別人だと言ったのに信じてもらえずたいへん*心に残りました*。
   n smug いい話だな。誰だろう。 | se=tin ; n=ダバイ/ダバイ/ダバイ
   k normal つぎのお便り。ラジオネーム連盟の*艦王《かんおう》*さん。
   u normal ぶつけた船が四十隻《よんじゅっせき》というのは話が大きくなりすぎていて正確には*三十九隻《さんじゅうきゅうせき》*で／{se=doka}残りの一隻《いっせき》はいま乗って書いているところ
   k wow 途切れた。 | g=.2
   n sad 四十隻《よんじゅっせき》だ。 | se=kane
   k normal 最後のお便り。ラジオネームは無記名で消印も無くて切手のかわりに*黒い髪の毛*が
   n angry 読むな。 | se=gan ; fx=mono ; g=.1 ; n=うしろの人だ/ﾋｪｯ""", tail=.8),
 ]),
 solo("y6", "spin", "none", "A joy アルペディア。 | se=jingle", tail=.9),

 dict(id="pil", name="石柱の林", chapter="5　石柱の林", sub="東都から徒歩 1.7 km", bgm="city", at="石柱の林", shots=[
  c("b6", M["b6"], """
   n smug この岩が私に似ているのは私が岩に似ているのではなく岩のほうが先に似てきたのであって／{t=考察その16　なぜ岩は私に似ているのか,se=pon}億年単位の*媚び*というものを私は初めて見た。
   k normal 似てない。
   n normal よく見ろ。 | pic=rushmore ; se=don ; g=.3
   k wow 似てきた。
   n joy だろう。
   k angry いま貼ったでしょ！ | se=tukkomi ; fx=shake ; n=フチが白い/ハサミの跡
   n smug 貼ったのではなく*歴史が追いついた*のだ。
   k normal 糊《のり》で追いつかないで。""", amb="wood"),
  c("b7", plus(M["b7"], n=at((.5, 0, 5), 190, **HOLD), k=at((1.7, 0, 5.3), 200, **E("考える")), z=Z((-3.4, 0, 13))), """
   k normal 岩の柱は水がひびを割ってできるんだけどそれは水が凍ると一割《いちわり》ふくらむからで／水筒を凍らせて割った経験が誰にでもあるように／{f=smile}この林は星が水筒を割った跡だと思うとちょっと親近感がわく。
   n normal 私はお茶を凍らせていないぞ。
   k smug 誰も聞いてない。 | se=tin
   n wow お茶は常温だ。 | se=gan ; n=お茶もある/自白三回目
   k normal お茶*も*あるんだ。""", amb="wood"),
 ]),
 solo("y3", "quiz", "none", "A normal この中《なか》に一人だけ*弁当*がいます。 | se=jingle2", tail=1.3),

 solo("cm6", "cm_four", "march", """
   Q normal 布告。帝国は本日《ほんじつ》より*午前四時《ごぜんよじ》を朝と定める*。 | se=taiko
   Q normal 四時《よじ》を夜とする者は寝坊の思想に毒された者であり／四時《よじ》に起きる者は愛国者であり／{se=boyon}四時《よじ》まで起きていた者については*今回だけ見逃す*。
   k normal これ総統が決めたでしょ。
   n smug 民意だ。
   A joy 帝国標準時。*四時《よじ》は朝*。 | se=fanfare""", tail=.6),

 dict(id="miss", name="東都", chapter="6　乗り遅れ", sub="もはや様式美", bgm="chase", at="東都", shots=[
  c("m1", st(S(52, 1), (-5.6, 1.5, -34), (-4.2, 1.2, 0), cast(n=RUN(-3, -29.5, -4.7), k=RUN(-1, -27.5, -3.9)), when={"train": 52, "dir": -1, "at": 1, "after": 31}, p2=(-5.6, 1.5, -36)), """
   n angry 待て待て待て待て荷物を忘れた！ | big=1 ; se=don ; fx=shake
   k angry *取りに戻った*から乗り遅れたの！ | se=tukkomi
   e normal プシュー。／ガタンゴトン。 | g=.1 ; miss=1 ; t=乗り遅れ ; n=人力の発車音/まだいたのか""", amb="city", tail=.8),
  c("m2", st(S(52, 1), (-5.9, 1.5, -10.2), (-4.7, 1.0, -5), cast(n=at((-5.1, 0, -5.5), 185, **HOLD), k=at((-4.2, 0, -5.2), 200, **E("腕を組む")), z=at((-6.0, 0, .5), 180)), p2=(-5.8, 1.5, -10)), """
   k normal 次は三十八《さんじゅうはっ》分後だよ。
   n sad 悪かったとは思っているのだが悪いのは私ではなく荷物を置いた椅子の座り心地であって／あれほど座りやすい椅子に荷物を置いたら荷物だって立ちたくなくなるだろう。／{f=normal}どうでもいい物だ。／{f=sad}どうでもいい物だから*走って取りに戻った*のだ。
   k normal 三十八《さんじゅうはっ》分のうち四分《よんぷん》は荷物の分だから差し引き三十四分《さんじゅうよんぷん》わたしは怒っていい計算になるんだけど／{f=smile}もう半分くらい使った。 | g=.3
   n normal 早いな。
   k normal 飽きた。 | se=tin ; n=後ろ/後ろの人近くなってない？/見るな""", amb="city"),
 ]),
 dict(id="wrong", name="六角柱の岩の海岸", chapter="7　乗り間違い", sub="今回はわざとです", bgm="ride2", at="六角柱の岩の海岸", shots=[
  c("e2", M["e2"], """
   k normal 総統この列車も逆だよ。
   n smug 知っているとも乗り間違いというのは知らずに乗るから間違いなのであって／知っていて乗ればそれは*寄り道*であり寄り道に間違いという概念はないのだから今回は一度も間違えていない。
   e normal ピンポーン。 | n=効果音さん生きてた/再就職できたのか
   k normal 本音は。
   n sad 確認しなかった。 | se=tin ; miss=1 ; t=乗り間違い""", at="東都 → 臨海工業地帯", spd=1, amb="train_in"),
  c("e3", plus(M["e3"], n=at((1.6, 0, 5), 200, **HOLD), r=at((.55, 0, 5.8), 170, **E("あばれる", 3, 12)), z=Z((4.6, 0, 13))), """
   r wow また六角形《ろっかっけい》！ どうして自然はいつも私より先に私の思いついたことをやっているのか／{f=normal}もう何を描いても岩に先を越されるから三日三晩《みっかみばん》悩んで私は*五角形《ごかくけい》*にすると決めたの！ | n=別人よはどうした
   k sad 五角形《ごかくけい》は敷き詰めると隙間《すきま》が空くんだよ。 | se=pon
   r wow 隙間《すきま》は*余白*と呼ぶの！ 余白は設計料がいちばん高いの！／{se=gan}でも雨が入るの！ | big=1 ; fx=shake
   n smile 入った雨はどうするんだ。
   r normal *心《こころ》の雨*と呼ぶの。 | g=.2 ; se=kane
   k sad 情緒の設計ミスだ。 | se=tukkomi
   r wow ところでその包みは*四角《しかく》*ね。二段《にだん》重ね？
   n angry *設計図*を見るような目で見るな！ | se=doka ; fx=face ; n=二段重ね/自白させられてる""", amb="shore"),
 ]),
 solo("cm3", "cm_iron", "none", """
   Q normal *鉄*。 | se=kane ; big=2
   Q normal 鉄分を摂るには鉄を食べるのがいちばん早いのですが／{se=gan}歯のほうが先に終わります。 | g=.3
   A normal 帝国製鉄弁当部。 | se=pinpon""", tail=.5),

 dict(id="l52", name="長距離列車 東都 → ゼロ鉱山67", chapter="8　売店", sub="立場がかかっています", bgm="ride2", shots=[
  c("c4", plus(M["c4"], n=at((0, 0, 6.3), -90, floor=False, **HOLD), o=at((-.3, 0, 8.9), 178, floor=False)), """
   n normal ドナチ弁当はあるかいや私が食べるのではなくあるかどうかだけを知りたいのであって／もしあるなら今日の私の立場というものが
   k wow 立場？
   o normal （*ない*） | dur=1.0 ; se=pinpon
   n joy 無いのか！ それは残念だ！ | se=clap ; fx=flash
   k normal なんで嬉しそうなの。
   n wow 残念すぎて顔が間に合わなかった。 | se=tukkomi ; n=ガッツポーズしてる
   o wow （*鉄ならある*） | dur=1.1 ; se=gan
   k sad 三回目にもなると鉄の｜並べ方《ならべかた》がすこし丁寧《ていねい》になってて断りにくい。""", spd=1, amb="train_in"),
  c("c1", M["c1"], """
   n smile 先生は腹が減っているか。
   k normal 減ってるよ。
   n normal どのくらいだ。
   k normal ふつう。
   n angry ふつうというのがいちばん困るのであってこちらにも量というものが
   k wow 量？
   n smug 旅の情緒の*量*だ。 | se=boyon ; n=苦しい/もう言え""", spd=1, amb="train"),
 ]),
 solo("cm4", "cm_shop", "shop", """
   u joy 奥さん見てよこの*ジェットパック*！ | se=fanfare
   u normal いまならもう一台つけてさらにもう一台つけてもう一台つけて／{se=drum}気づいたら*四十台《よんじゅうだい》*あるんだけど／{se=doka}これ全部ぶつけちゃってもう無いんだよね！
   n normal 売る物が無いじゃないか。
   u joy だから今なら*無料*！ | se=clap
   A normal お電話はお近くの電話のある所から。／{se=tin}電話はありません。""", tail=.5),

 dict(id="mine", name="ゼロ鉱山67", chapter="9　ゼロ鉱山67", sub="今度こそ火気厳禁です", bgm="mine", at="ゼロ鉱山67", shots=[
  c("d2", lambda D: {**M["d2"](D), "cam": {"pos": mv((107.0, .6, 136.2), (107.2, .6, 136.0), D), "look": mv((111.6, -1.2, 129.5), None, D), "fov": 62, "clear": True, "sway": .02, "linear": True},
                     "actors": {"n": act(D, (109.6, -1.2, 131.6), 100), "k": act(D, (109.0, -1.2, 130.2), 90)}}, """
   h normal いらっしゃい。硫黄がとても安い。
   n smile 知っている。
   h normal 硫黄がとても安いのは硫黄がたくさん余っているからで余っているのは誰も買わないからで／誰も買わないのは私が硫黄がとても安いとしか言わないからだと*昨日気づいた*のですが／{se=tin}気づいたところで言えることが増えるわけではありませんでした。 | g=.3 ; n=自我/急にどうした
   k sad 全部ください。 | g=.2
   h normal いらっしゃい。 | se=gan ; n=戻った""", amb="snow"),
  c("d4", plus(M["d4"], n=at((160.6, -13, 151.4), -45, probe=2, **HOLD), k=at((161.8, -13, 151.2), -45, probe=2)), """
   k normal 温泉で卵《たまご》みたいな匂いがするのはじつは硫黄じゃなくて硫化水素の匂いで／{t=考察その17　この匂いは何なのか,se=pon}純粋な硫黄はほとんど匂わないんだから／{f=smug}総統のその包みから*卵焼きの匂い*がするのは山のせいではないよね。
   n wow 山のせいだ。 | se=gan ; big=1
   k normal 山は甘い匂いがするの。
   n smug 甘い山もある。／{f=normal}甘くないほうがよかったか。
   k wow え。
   n smug 山の話だ。 | se=tin ; n=自白四回目/かわいい""", amb="cave", at="ゼロ鉱山67　坑道"),
  c("d5", plus(M["d4"], n=at((160.6, -13, 151.4), -45, probe=2, **HOLD), k=at((161.8, -13, 151.2), -45, probe=2), g=at((160.0, -13, 150.8), -30, probe=2, **E("煙草"))), """
   g normal 禁煙して三日になる。
   k joy えらい！ | se=clap
   g normal 連続した三日ではなく人生で*合計して*三日なのだが／合計していいなら人間はだいたい何かしらの偉業を成しているのだから／{f=wow}これは煙草ではなく鉛筆だ。
   n normal 煙が出ているぞ。
   g normal 芯は炭素だから燃える。
   k wow ここの山は何が採れるんだっけ。 | g=.3
   n normal 硫黄だな。
   k sad よく燃えるんだよね。
   n normal よく燃えるな。 | g=.2 ; se=hyu""", amb="cave", at="ゼロ鉱山67　坑道", tail=.5),
 ]),
 solo("bom", "boom", "none", "", min=3.2),
 dict(id="afro", name="ゼロ鉱山67", chapter="", sub="", bgm="none", at="ゼロ鉱山67", shots=[
  c("d7", M["d7"], """
   k normal 生きてる。 | g=.5 ; se=tin
   n normal 包みは無事だ。
   k normal *自分の頭*の心配をして。 | se=tukkomi ; n=アフロwww/昭和/爆発オチ
   n smug 髪は生えるが卵《たまご》は。
   k smug 卵《たまご》は？
   n wow 卵《たまご》は山で採れる。 | se=moo""", amb="snow", afro=1),
 ]),
 solo("y4", "bounce", "none", "A joy アルペディア。 | se=jingle ; g=1.2", tail=1.4),

 dict(id="quiz", name="", chapter="", bgm="shop", shots=[
  card("qz", "quizshow", """
   A joy *アルペディア横断クイズ*！ | se=fanfare
   A normal 第一問。帝国の元首が今朝四時《よじ》から研いでいたものは次のうちどれでしょう。／{pic=q1}一番《いちばん》。米。／二番《にばん》。米。／{se=boyon}三番《さんばん》。*愛国心*。
   n angry 三番《さんばん》！ | se=beep2
   e normal ブブー。 | n=音源代をけちるな
   k smile 二番《にばん》。
   A normal 正解は*一番《いちばん》*です。 | se=gan
   k angry 同じでしょ！ | se=tukkomi
   A normal 第二問。硫黄は。
   h normal とても安い。 | se=pinpon ; n=強い/優勝候補
   A normal 最終問題。作ったお弁当を渡すときにいちばん大事なことは何でしょう。 | se=drum
   n smug 順序だなまず弁当ではないと言って相手を油断させてから荷物として預けておいて／三つほど場面が過ぎたころに相手が勝手に開けるのを待つというのが
   k smile 総統。
   n wow 一般論だ。 | se=tin ; n=全部言った/作戦漏洩""", tail=.6),
 ]),
 dict(id="sea", name="フェリー ヨミ港30 → ホタル島港", chapter="10　フェリー", sub="酔わない方法が見つかる", bgm="sea", shots=[
  c("f7", fe(8, 1, 1900, (-64, 24, 86), (0, 20, -14), lambda D: {"H": act(D, (0, 2, -84), -30, floor=False, **E("腕を組む"))}, p2=(-58, 22, 80)), """
   k smug 船酔いというのは船が揺れるから酔うのであって船より大きければ揺れないのだから／{t=考察その18　酔わない方法,se=pon}理論上わたしはもう*二度と酔わない*。 | vx=big ; g=.3
   n wow 先生その理屈で海に立つな。 | fx=zoom ; n=あんたもか
   k joy すごい！ 酔わない！ ただし*船に乗ってない*！ | vx=big ; se=doka ; big=1
   n angry 気づくのが海より深い！ | se=tukkomi
   k sad 足が冷たい。 | vx=big ; se=tin""", spd=1, amb="ferry"),
  c("f6", plus(M["f6"], n=at((-2.6, 4, 13.5), 90, floor=False, **HOLD), k=at((-2.6, 4, 14.5), 90, floor=False), c=at((-2.5, 4, 15.6), 100, floor=False, **E("敬礼", 0, 4))), """
   c wow よう船長だ舵《かじ》を取ろうとしたら舵《かじ》のほうが*取れた*んだが元気にしてるか！ | pic=wheel ; se=boyon
   k angry 元気の前に言うことがあったでしょ！ | se=tukkomi
   c normal 舵《かじ》が無くてもこの星は丸いからまっすぐ行けばいつか必ず帰ってくるのであって／{f=wow}つまり遭難というのは*長めの帰り道*だ！ | n=名言/船長を替えろ
   n smug 帝国の外交方針と同じだな。
   k sad 二人とも海図を見て。
   c wow さっき風で飛んだ！ | se=hyu ; big=1""", spd=1, amb="ferry"),
 ]),
 solo("cm5", "cm_betsu", "march", """
   Q normal 顔を知られすぎたあなたへ。帝国は*別人*を求めています。 | se=taiko
   d normal 別人です。
   s wow 別人です！
   r wow 別人よ！
   g normal 別人だ。
   u joy 別人さ！
   c wow 別人だ！
   Q normal 別人は裏切らない。／{se=kane}なぜならもう*別人だから*だ。
   A joy 資格不問。本人不可。 | se=pinpon""", tail=.6),

 dict(id="court", name="", chapter="", bgm="mine", shots=[
  card("co", "court", """
   s wow 突然ですが*裁判*です！ | se=gavel ; big=1
   n wow 何の。 | g=.1
   s normal 被告人ネムリは三回にわたる放送のあいだ包みの中身を*弁当ではない*と主張しつづけた疑いであり／裁判長はこの私サクラではない者がつとめます。
   k smug 検察側は被告が今朝四時《よじ》に米を研いだことと箸《はし》が鳴ったことと卵焼きの匂いがすることを証拠として提出します。 | se=e_don ; pic=evidence ; n=証拠多すぎ/検察つよい
   n smug 異議がある米を研いだからといって炊いたとは限らないし炊いたからといって詰めたとは限らないし／詰めたからといって*食べさせたい*とは／{se=gan,f=wow}限らない。 | se=gavel
   k smile いま一段ずつ認めたよ。 | n=自爆/階段状の自白
   s wow 証人を呼びます！
   h normal いらっしゃい。硫黄がとても安い。 | se=tin
   s normal 参考になりました。 | n=ならない
   s wow *判決*！ | se=drum ; big=1
   s joy 被告人を*別人*とみなし無罪とします！ | g=1.1 ; se=gavel ; fx=flash
   n joy 勝った！ | se=clap ; big=1
   k normal 本人じゃなくなったけどいいの。
   n sad よくない。 | se=tin ; g=.2 ; n=制度が悪い（二回目）""", tail=.5),
 ]),
 solo("cm7", "cm_donachi", "none", """
   o normal （連盟からのお知らせです） | dur=1.6 ; se=beep2
   o normal （とくにありません） | dur=1.8
   A normal 提供。地球連盟。 | se=pinpon""", tail=.5),

 dict(id="isle", name="ホタル島", chapter="11　ホタル島", sub="雪です（三回目）", bgm="isle", at="ホタル島", shots=[
  c("i2", plus(M["g2"], n=at((-.6, 0, -10), 165, **HOLD), k=at((.7, 0, -10), 185, **E("ふるえる"))), """
   k sad 寒い。
   n normal ほら。 | g=.2
   k normal なにこれ。
   n smug *荷物*だ。抱えていると温かいという以外に特に用途のない荷物だから先生が持っていろ。／{f=wow}振るな。 | pic=pass
   k wow 振ったらカタカタ鳴った。
   n normal *箸《はし》*の音だ。 | se=tin
   k normal いま箸《はし》って。
   n angry *端《ハジ》*だと言ったのだ物には端《ハジ》があるだろう端《ハジ》が鳴ったのだ！ | se=gan ; fx=face ; n=自白五回目/端が鳴る""", amb="shore"),
  c("i3", st(PO("ホタル島港"), (2.2, 1.5, -15.2), (.4, .9, -8), cast(n=at((-.9, 0, -10), 165), k=at((.1, 0, -10), 180, **HOLD), m=at((1.35, 0, -9.6), 205), z=at((-2.0, 0, -6.6), 170)), p2=(1.9, 1.5, -15.2)), """
   m normal それ朝の四時《よじ》に詰めたのにまだ温かいのは入れ物がいいからではなくて／ここに来るまで誰かが*ずっと抱えていたから*だよ。 | g=.3
   n wow どこから出てきた。 | se=pinpon
   m normal 海から。
   n normal そうか。／{f=smug}適当なことを言うな私は抱えていたのではなく落とすと音がするから持っていただけで／音がしたら先生が何の音かと心配するだろう。
   k smile ふうん。 | g=.2
   n angry ふうんとは何だ。
   k smile ふうん。 | se=kira ; n=ふうん/ふうん/ふうん""", amb="shore"),
 ]),
 solo("y5", "omiku", "none", "", min=1.6),

 dict(id="back", name="アキバ住宅地", chapter="12　帰るまでが放送", sub="残り時間 わずか", bgm="end", at="アキバ住宅地", shots=[
  c("j1", plus(M["i3"], n=at((-.6, 0, 2), 170), k=at((.7, 0, 2), 185, **HOLD), z=at((-.35, 0, 2.9), 178), d=at((2.3, 0, 3.8), 215)), """
   k normal 着いたよ。
   n smug 着いたな。それで最後に言っておくことがあるのだがその前に前提として／弁当というのは食べさせたいから作るのではなく米《こめ》が余ったから結果として弁当の形になるだけで／{f=normal}だから先生が前回も前々回も鉄しか売っていない売店の前で*少しだけ黙った*のを／{f=sad}私が覚えていたこととはまったく何の関係もないし／{f=smug}そもそも私が言いたいのは卵焼きの塩加減の責任は*ニワトリ*にあるということだ。
   k normal 総統。
   n normal なんだ。
   k smile 後ろ。 | se=gan ; fx=mono ; n=総統うしろ/ついに来た/後ろ後ろ
   n normal 今は大事な話をしているのだから後ろは後にしろ。""", amb="home"),
  dict(id="ed", make=M["ed"], amb="train", roll=True, lines=L("""
   n normal 塩《しお》というものは入れた瞬間には入っていないのと同じ顔をしているくせに後から効いてくるのであってこれは政治にも言えることだが／いまは政治の話をしたいのではなく砂糖にするか塩《しお》にするかで一時間迷ったという話をしたいのでもなく／帝国の備蓄に砂糖が無かったから塩《しお》にしたのだと思われるのは心外なので言っておくがあれは*わざわざ選んだ｜塩《しお》*だ。
   k smile いただきます。 | g=.3
   n wow 待て先生その前に説明が要るのだがまず卵焼きの*端《はし》*が焦げているのは焦げたのではなく
   """), tail=0),
  card("zz", "off", "", min=2.6),
 ]),
]

YOMI = [*YOMI0, ("研い", "とい"), ("研ぐ", "とぐ"), ("荷物", "にもつ"), ("風呂敷包み", "ふろしきづつみ"), ("包み", "つつみ"), ("今朝", "けさ"), ("一人", "ひとり"), ("九人", "きゅうにん"), ("九つ", "ここのつ"), ("八つ", "やっつ"),
        ("匂い", "におい"), ("匂わ", "におわ"), ("卵焼き", "たまごやき"), ("温かい", "あたたかい"), ("足もと", "あしもと"), ("座り心地", "すわりごこち"), ("媚び", "こび"), ("億年", "おくねん"), ("別人手当", "べつじんてあて"), ("本人手当", "ほんにんてあて"),
        ("米", "こめ"), ("二段", "にだん"), ("中身", "なかみ"), ("判決", "はんけつ"), ("二人とも", "ふたりとも"), ("三日", "みっか"), ("煙草", "たばこ"), ("前々回", "ぜんぜんかい"), ("詰めた", "つめた"), ("間に合わ", "まにあわ"), ("遭難", "そうなん"), ("通勤", "つうきん")]
