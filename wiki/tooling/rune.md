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
5. รันเทสต์ทั้ง workspace ใน debug: `debug_assert!` ของ Rune จับ bug ที่ release ผ่านไปเงียบ ๆ, motion gate (`shell/motion_tests.rs`) จับการเคลื่อนไหวที่
   เปลี่ยนไป และมือสุ่ม (`shell/wandering_tests.rs`) กดทุกอย่างที่คนกดได้ขณะที่ของเดิมยังเคลื่อนอยู่. แถวใน `ALLOW` ที่ชี้ชื่อ element ของ rune-kit ต้องตามชื่อใหม่
6. ปล่อยมือสุ่มให้นานขึ้น (ราวสามนาที): `ORE_RUNS=10 cargo test -p ore-desktop the_window_holds`
7. ลองถอดสิ่งที่ Ore ทำเพราะข้อจำกัดของ Rune (ข้างล่าง) แล้วรันเทสต์ที่เฝ้ามัน: ผ่านเมื่อไรก็ถอดได้
8. เทียบกับตัวเดิมที่ Ore เหมือนกันทุกบรรทัด: ความเร็วด้วย [`scale`](speed.md) และภาพด้วย `ore --script … --out …` ของทั้งสองตัวทีละ frame
   (tooling ของ Rune อยู่ใน debug build เท่านั้น). สิ่งที่มาจาก worker (logo, ผลค้น, notice) มาถึงคนละ frame ได้ทุกครั้งที่เล่น จึงเล่นตัวเดิมเทียบกับตัวมันเองด้วยก่อนเชื่อว่าต่าง

## ตัวที่ใช้อยู่

`9041fe224` (`dev`, 2026-12-27). สิ่งที่ Ore ต้องอยู่กับมัน:

- **สิ่งที่กำลังจางหายอยู่ใน `memo` ค้างบนจอ** ถ้าที่ที่ถือมันถูกถอดออกในทันที เช่นหน้าต่างถูกย่อจนไม่มีที่ให้ list. Rune เก็บส่วนที่หายไปชั่วคราวไว้ใช้ต่อทั้งก้อน (*parking*,
  [#11696](https://github.com/anomalyco/rune/pull/11696), [#11781](https://github.com/anomalyco/rune/pull/11781)) แต่ลูกที่กำลังออกไม่ได้อยู่ใน tree ของก้อนนั้นแล้ว
  จึงถูกเสียบกลับโดยไม่มีแม่และไม่มีใครขยับมันอีก (`retire_removed_nodes`, `rune-runtime/src/runtime/commit/apply/exits/retire.rs`).
  **ใช้ `memo` เฉพาะกับสิ่งที่แทบไม่มีอะไรจางออกในนั้น**: การ์ดที่พับและตัวเมลใช้ แถวของ list ไม่ใช้ เพราะทุกครั้งที่เปิดเมลวงแหวนของแถวจางหาย และ list คือสิ่งแรกที่หน้าต่างแคบทิ้ง.
  ให้วงแหวนหายทันที (`Transition::none()`) ไม่ได้ เพราะ motion gate นับว่ากระตุก. แถวที่ถูกลบออกจาก list ไม่ทิ้ง slot ที่ไม่สะอาดไว้อย่างใน Rune ตัวก่อนแล้ว
  ถ้าจะลองอีก ทางที่เหลือคือให้วงแหวนอยู่ในแถวตลอดแล้วเปลี่ยนแค่ความจาง. `what_a_row_loses_goes_with_its_list` เฝ้าเรื่องนี้
- **popover ถูกวาดทับ dialog** ถ้า Ore ไม่บอกลำดับเอง ([อะไรอยู่บนอะไร](../design/design-system.md)). `a_question_lies_over_the_list_it_was_asked_from` เฝ้าเรื่องนี้
- **⌘Z บน Mac ไม่ถึง Ore** เมื่อ field ที่พิมพ์อยู่ไม่มีอะไรให้เอาคืน ([ไฟล์ที่เอาออกจากเมล](../writing/files.md))

เทียบกับ `fe9b5cfd5` ที่ใช้ก่อนหน้า:

- **ภาพ** — 150 scene ทั้งสว่างและมืด กับมือสุ่ม 40 ชุดทีละ frame ต่างกันสองที่: ชื่อหัวข้อใน sidebar ขึ้นไป 2 pt อยู่กลางพื้น hover ของมัน ([#10893](https://github.com/anomalyco/rune/issues/10893))
  และปุ่มล้างของช่องค้นชิดขอบขึ้น 2 pt ช่องจึงแสดงคำได้ยาวขึ้น ([#12396](https://github.com/anomalyco/rune/pull/12396))
- **debug build ไม่หยุดเองแล้ว** ตัวก่อนหยุดที่ข้อตรวจของตัวเองราวหนึ่งในเจ็ดของการสุ่ม; ตัวนี้ผ่าน 60 ครั้งรวด มือสุ่มจึงรันกับเทสต์อื่นทุกครั้ง และเปิดแอปใน debug ได้ตามปกติ
- **ความเร็ว** (ค่ากลางของรอบที่ดีที่สุดในห้ารอบ เล่นสลับกัน) — element ใหม่จำนวนมากไม่แพงแบบกำลังสองแล้ว ([#11820](https://github.com/anomalyco/rune/pull/11820)):
  เปิดบทสนทนายาว 34 → 26 ms, ปฏิทินเปลี่ยนสัปดาห์ 16.5 → 13.0 และเดือน 15.1 → 13.3. ที่เหลือรวมทั้งการกดใน list ต่างกันไม่เกินราวหนึ่งในสิบ ทั้งสองทาง
