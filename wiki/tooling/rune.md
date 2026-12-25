---
sources:
  - Cargo.toml
  - rust-toolchain.toml
---

# Bump Rune

เกี่ยวข้อง: [ขนาดของแอป](size.md), [Release](release.md)

1. ดู `git show <rev>:Cargo.toml` ใน repo Rune → เทียบรายการ `[patch.crates-io]`
2. เปลี่ยน rev ทุกบรรทัดใน root `Cargo.toml` และใน `README.md` + toolchain ใน `rust-toolchain.toml` ให้ตรงกับ Rune
3. เทียบ `[features]` ของ `crates/rune/Cargo.toml` กับรายการ feature ใน root `Cargo.toml`: Ore ไม่เอา default ทั้งชุด จึงต้องเพิ่ม feature ใหม่ที่
   ใช้เอง และไม่มีอะไรเตือนถ้าขาด นอกจากของที่หายไป
4. `cargo check` ต้องไม่มี `Patch ... was not used` → `scripts/arch-check.sh`
5. รันเทสต์ทั้ง workspace ใน debug: `debug_assert!` ของ Rune จับ bug ที่ release ผ่านไปเงียบ ๆ และ motion gate (`shell/motion_tests.rs`) จับการเคลื่อนไหวที่
   เปลี่ยนไป. แถวใน `ALLOW` ที่ชี้ชื่อ element ของ rune-kit ต้องตามชื่อใหม่
6. ปล่อยมือสุ่มลงบนหน้าต่างใน build แบบ release (`shell/wandering_tests.rs`):
   `ORE_RUNS=20 cargo test --profile release-quick -p ore-desktop the_window_holds -- --ignored`
7. เทียบกับตัวเดิมที่ Ore เหมือนกันทุกบรรทัด: ความเร็วด้วย [`scale`](speed.md) และภาพด้วย `ore --script … --out …` ของทั้งสองตัวทีละ frame
   (tooling ของ Rune อยู่ใน debug build เท่านั้น)

## ตัวที่ใช้อยู่

`fe9b5cfd5` (`dev`, 2026-12-24). Rune รุ่นนี้เก็บ element tree เป็น slot ที่ไม่ย้าย และเก็บส่วนของหน้าต่างที่หายไปชั่วคราวไว้ใช้ต่อ (*parking*,
[#11696](https://github.com/anomalyco/rune/pull/11696), [#11781](https://github.com/anomalyco/rune/pull/11781)). สิ่งที่ถูก park คือสิ่งที่อยู่ใน `rune::memo`
และงานนั้นยังไม่นิ่ง. สองเรื่องที่ Ore ต้องอยู่กับมัน:

- **สิ่งที่กำลังจางหายอยู่ใน `memo` ค้างบนจอ** ถ้าที่ที่ถือมันถูกถอดออกในทันที เช่นหน้าต่างถูกย่อจนไม่มีที่ให้ list. Rune park ทั้งก้อน แต่ลูกที่กำลังออกไม่ได้อยู่ใน tree ของมันแล้ว
  จึงถูกเสียบกลับโดยไม่มีแม่และไม่มีใครขยับมันอีก (`retire_removed_nodes`, `rune-runtime/src/runtime/commit/apply/exits/retire.rs`).
  **ใช้ `memo` เฉพาะกับสิ่งที่แทบไม่มีอะไรจางออกในนั้น**: การ์ดที่พับและตัวเมลใช้ แถวของ list ไม่ใช้ เพราะทุกครั้งที่เปิดเมลวงแหวนของแถวจางหาย และ list คือสิ่งแรกที่หน้าต่างแคบทิ้ง.
  สองทางที่ลองเพื่อให้แถวใช้ได้ไม่พอ: ให้มันหายทันที (`Transition::none()`) motion gate นับว่ากระตุก, ให้วงแหวนอยู่ในแถวตลอดแล้วเปลี่ยนแค่ความจาง เงาหาย แต่แถวที่ถูกลบออกจาก list ยังทิ้ง slot ที่ไม่สะอาดไว้
  (`mail_in_trash_offers_to_come_back` หยุดใน debug).
  `what_a_row_loses_goes_with_its_list` เฝ้าเรื่องนี้; การ์ดกับตัวเมลไม่ทิ้งอะไรที่มองเห็นได้ในการสุ่มกดแล้วย่อ 5,000 ครั้ง
- **debug build หยุดเองได้** เมื่อกดเร็วกว่าที่ภาพเคลื่อนไหวจบ: `clean span own mismatch` (`keep_scan.rs`), `dead slot has non-empty topo` (`topo.rs`) และจำนวน slot ที่ park ไม่ตรง
  (`cache_commit.rs`). ราวหนึ่งในเจ็ดของการสุ่ม 26 ครั้งติดกันเจอสักข้อ. release ไม่มีข้อตรวจเหล่านี้และภาพที่ได้ตรงกับ Rune ตัวก่อน จึงลองแอปด้วยมือใน `--profile release-quick`
  และมือสุ่มเป็น `#[ignore]` จน debug ผ่านได้

เทียบกับ `2dbc911bc` ที่ใช้ก่อนหน้า:

- **ภาพ** — มือสุ่ม 400 ชุดทีละ frame ต่างกันเฉพาะพื้นของ tooltip (ตัวเก่าวาดซีดเกินไป) กับ frame กลางการจางไม่กี่อันที่ต่างไม่ถึง 7 ใน 255
- **ใช้นาน** — 24,000 ครั้งไม่ช้าลงและหน่วยความจำไม่โต
- **การกดใน list ช้าลงราวหนึ่งในสิบ** คือ 1 ถึง 2 ms (ฉบับถัดไป 16.6 → 18.6, ติดธง 6.4 → 7.3, archive 5.2 → 6.5). บทสนทนายาวไม่ช้าลงเพราะ `memo` ของการ์ด (พิมพ์หนึ่งตัวในคำตอบ
  5.9 → 5.1) แต่เปิดครั้งแรกช้าลง (36 → 48)
- **element ใหม่แพงขึ้น** เมื่อ element ใหม่และที่เปลี่ยนใน frame เดียวมีมากทั้งคู่ (`OldTreeView::old_slot_by_id` ไล่หาทีละตัว โตเป็นกำลังสอง). ปฏิทินที่มีนัดวันละ 25 รายการเปลี่ยนสัปดาห์
  17.7 → 21.2 ms และเดือน 15.9 → 18.8; วันละ 5 รายการใช้ 7 และ 14 ms. ลด element ต่อรายการจึงได้ผลกว่าที่เคย (`features/calendar/src/chips.rs`)
