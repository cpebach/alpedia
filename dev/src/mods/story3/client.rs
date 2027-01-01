//! ストーリー vol.3 の画面側：vol.1 と同じ画面（`story::client`）に、この巻の物（触れる物・選ぶ欄）を渡す。

use crate::client::addon::{ClientAddon, ClientCx};
use crate::core::scenery::Scenery;
use crate::core::world::World;
use crate::mods::story::client::{make, Host};
use crate::mods::story::flow::Book;
use crate::mods::story::script::Choice;
use crate::util::v3::V3;
use crate::util::Val;

use super::addon::Story3Addon;

pub fn client_addon(cx: &mut ClientCx<'_>) -> Result<Box<dyn ClientAddon>, String> {
    make::<Story3Addon>(cx)
}

impl Host for Story3Addon {
    const BOOK: &'static Book = &super::BOOK;
    const TAGS: &'static [(&'static str, &'static str, &'static str)] = &[
        ("guest1", "銀行家の卓（E で聞く）", "銀行家の話を聞く"), ("guest2", "議員の卓（E で聞く）", "議員の話を聞く"), ("guest3", "造船家の卓（E で聞く）", "造船家の話を聞く"),
        ("shelf", "背の擦れた本（E で触れる）", "本棚を調べる"), ("ledger", "表紙のない帳面（E で写す）", "名簿を写す"),
        ("part1", "ポッドの外板（E で調べる）", "外板を調べる"), ("part2", "ポッドの座席（E で調べる）", "座席を調べる"), ("part3", "ポッドの銘板（E で調べる）", "銘板を調べる"),
        ("order", "焼け残った発注書（E で読む）", "発注書を読む"), ("stand", "証言台（E で答える）", "証言台に立つ"), ("box", "航海記録箱（E で開ける）", "記録箱を開ける"),
        ("tani", "鉱山州の議員の席（E で話し合う）", "鉱山州の議員と話す"), ("hama", "港湾州の議員の席（E で話し合う）", "港湾州の議員と話す"),
        ("ishi", "傷痍軍人会の議員の席（E で話し合う）", "傷痍軍人会の議員と話す"), ("vote", "投票台（E で票を入れる）", "票を入れる"),
        ("father", "当主の椅子（E で話す）", "当主と話す"), ("clock", "時計台（E で懐中時計を置く）", "懐中時計を置く"), ("podium", "演壇（E で証言する）", "証言する")];
    const PRIMARY: &'static [(&'static str, &'static str)] = &[("bike", "seat"), ("artemis", "seat"), ("heron", "seat")];
    const MARK_DEVICE: &'static [(&'static str, (&'static str, &'static str))] = &[("helm", ("artemis", "seat"))];

    fn is_active(&self) -> bool {
        self.active
    }
    fn state(&self) -> &Val {
        &self.st
    }
    fn scenes(&self) -> &Vec<Scenery> {
        &self.scenes
    }
    fn tag_point(&self, tag: &str) -> Option<V3> {
        self.tag_usable(tag).then(|| self.points.get(tag).copied()).flatten()
    }
    fn goal_ok(&self, id: &str) -> bool {
        self.goal(id)
    }
    fn goal_progress(&self, w: &World, id: &str) -> String {
        self.progress(w, id)
    }
    fn mark(&self, w: &World, key: &str) -> Option<V3> {
        self.where_(w, key)
    }
    fn device_at(&self, w: &World, role: &str, def: &str) -> Option<V3> {
        self.devpos(w, role, def)
    }
    fn choice_now(&self) -> Option<&'static Choice> {
        self.choice_ready()
    }
}
