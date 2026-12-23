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

## เลือก rev ไหน

`dev` ของ Rune รับหลายร้อย commit ต่อวัน และ rev ล่าสุดไม่ใช่ rev ที่ดีที่สุดเสมอ. pin อยู่ที่ `2dbc911bc` (2026-12-22) ซึ่งเป็นตัวสุดท้ายก่อนที่ Rune จะเปลี่ยนที่เก็บ element
tree ทั้งต้นเป็น slot ที่ไม่ย้าย (EG2, [#11520](https://github.com/anomalyco/rune/pull/11520)) และเก็บส่วนของหน้าต่างที่หายไปชั่วคราวไว้ใช้ต่อ (parking,
[#11696](https://github.com/anomalyco/rune/pull/11696), [#11781](https://github.com/anomalyco/rune/pull/11781)). ถึง `60692252b` (2026-12-23) งานนั้นยัง
ตามแก้อยู่ทุกวัน (#11762, #11774, #11831, #11843 ซึ่งแอปล้มเมื่อสลับหน้า, #11914) และยังเหลือตัวที่ Ore เจอ:

- ย่อหน้าอ่านเมลแล้วเปิดเมลเดิมอีกครั้ง: หน้าที่ถูก park ไว้กลับมาอยู่ใต้ pane ที่เพิ่งสร้าง. `Scene::unpark_subtree` สั่งให้มันบอกตำแหน่งใหม่ แต่
  `enqueue_presented_children` (`rune-motion/src/scene/resting/present.rs`) ข้ามทั้งกิ่งของ pane ใหม่โดยถือว่าไม่มีอะไรค้างอยู่ใต้มัน.
  debug build หยุดที่ `debug_assert!` ตรงนั้น ส่วน release ทิ้งตำแหน่งที่สั่งไว้ไปเงียบ ๆ
- `the_open_message_chosen_again_brings_its_page_back_into_sight` (`apps/desktop/src/app/choosing/tests.rs`) ล้มที่ rev ที่มี bug นี้: bump ข้าม EG2 ได้เมื่อมันผ่าน
