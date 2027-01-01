//! ストーリー vol.2 の画面側：vol.1 と同じ画面（`story::client`）に、この巻の物（触れる物・光る枠・選ぶ欄）を渡す。

use crate::client::addon::{ClientAddon, ClientCx};
use crate::core::scenery::Scenery;
use crate::core::world::World;
use crate::mods::story::client::{make, Ghosts, Host};
use crate::mods::story::flow::Book;
use crate::mods::story::script::Choice;
use crate::util::v3::V3;
use crate::util::Val;

use super::addon::Story2Addon;
use super::stage;

pub fn client_addon(cx: &mut ClientCx<'_>) -> Result<Box<dyn ClientAddon>, String> {
    make::<Story2Addon>(cx)
}

impl Host for Story2Addon {
    const BOOK: &'static Book = &super::BOOK;
    const TAGS: &'static [(&'static str, &'static str, &'static str)] = &[
        ("melter", "溶解炉（E で氷を入れる）", "溶解炉に氷を入れる"), ("rain", "雨の都の端末（E で話し合う）", "雨の都と話し合う"),
        ("storm", "嵐の都の端末（E で話し合う）", "嵐の都と話し合う"), ("sunny", "晴れの都の端末（E で話し合う）", "晴れの都と話し合う"),
        ("podium", "演壇（E で立つ）", "演壇に立つ"), ("captain", "艦外電話（E で艦長と話す）", "艦長と話す"),
        ("record1", "保管庫の記録 その一（E で読む）", "記録を読む"), ("record2", "保管庫の記録 その二（E で読む）", "記録を読む"),
        ("record3", "保管庫の記録 その三（E で読む）", "記録を読む"), ("scope", "望遠鏡（E でのぞく）", "望遠鏡をのぞく"),
        ("order", "命令書（E で判を押す）", "命令書に判を押す")];
    const PRIMARY: &'static [(&'static str, &'static str)] = &[("radio", "computer"), ("bike", "seat")];
    const MARK_DEVICE: &'static [(&'static str, (&'static str, &'static str))] = &[("radio", ("radio", "computer")), ("ride", ("bike", "seat")),
        ("boot", ("flagship", "computer")), ("prog", ("battery", "computer")), ("shots", ("battery", "computer"))];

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
    /// 第5章：旗艦の穴（水色）と、推進モジュールを付ける所（緑）
    fn ghost_cells(&self, w: &World) -> Ghosts {
        if self.cid() != "fleet" {
            return vec![];
        }
        let Some(c) = self.con(w, "flagship") else { return vec![] };
        let mut cells: Vec<_> = self.holes_left(w).into_iter().map(|h| (h, [0.3, 0.95, 1.0])).collect();
        cells.extend(stage::FLAG_MODULES.iter().filter(|h| !c.index.contains_key(*h)).map(|h| (*h, [0.4, 1.0, 0.7])));
        vec![(c.id.clone(), cells)]
    }
}
