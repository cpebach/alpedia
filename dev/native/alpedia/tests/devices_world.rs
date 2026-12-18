//! ワールドが要る機器のテスト（dev/tests/test_survival.py・test_rail.py・test_bed.py・test_door.py・test_actuator.py の写し）。
//! World の読み込み・物理（ほかの担当）ができるまでは #[ignore]。中身はそのとき元のテストから写す。

#[test]
#[ignore = "要る：World::load と物理の 1 ステップ（担当：ワールド・物理）。test_survival.py：初期キット・掘る・水・目標・リスポーン"]
fn survival_flow() {
    todo!("担当: ワールド・物理ができたら test_survival.py を写す")
}

#[test]
#[ignore = "要る：World::load・World::raycast・物理（担当：ワールド・物理）。test_rail.py：電車がレールに沿って走る・車止め・乗り継ぎ"]
fn rail_riding() {
    todo!("担当: ワールド・物理ができたら test_rail.py を写す")
}

#[test]
#[ignore = "要る：World::load・World::save・World::raycast（担当：ワールド）。test_bed.py：ベッドでリスポーン地点・エレベーターの行き来"]
fn bed_and_elevator() {
    todo!("担当: ワールドができたら test_bed.py を写す")
}

#[test]
#[ignore = "要る：World::interact・Construct::rebuild（担当：ワールド・構築物）。test_door.py：開いた扉は形から外れる・視線で閉められる"]
fn door_through_world() {
    todo!("担当: ワールドができたら test_door.py の残りを写す")
}

#[test]
#[ignore = "要る：Construct::rebuild の rotors・World::merge_constructs（担当：構築物・ワールド）。test_actuator.py：回す・付ける・外す"]
fn actuator_attach_detach() {
    todo!("担当: 構築物ができたら test_actuator.py を写す")
}
