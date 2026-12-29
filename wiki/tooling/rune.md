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
   ใช้เอง และไม่มีอะไรเตือนถ้าขาด นอกจากของที่หายไป (ขาด `dx12-backend` แล้ว Ore บน Windows วาดด้วย CPU แทนการ์ดจอ ทั้งที่ build ผ่าน)
4. `cargo check` ต้องไม่มี `Patch ... was not used` → `scripts/arch-check.sh`
5. รันเทสต์ทั้ง workspace ใน debug: `debug_assert!` ของ Rune จับ bug ที่ release ผ่านไปเงียบ ๆ, motion gate (`shell/motion_tests.rs`) จับการเคลื่อนไหวที่
   เปลี่ยนไป และมือสุ่ม (`shell/wandering_tests.rs`) กดทุกอย่างที่คนกดได้ขณะที่ของเดิมยังเคลื่อนอยู่. แถวใน `ALLOW` ที่ชี้ชื่อ element ของ rune-kit ต้องตามชื่อใหม่
6. ปล่อยมือสุ่มให้นานขึ้น (ราวสามนาที): `ORE_RUNS=10 cargo test -p ore-desktop the_window_holds`
7. ลองถอดสิ่งที่ Ore ทำเพราะข้อจำกัดของ Rune (ข้างล่าง) แล้วรันเทสต์ที่เฝ้ามัน: ผ่านเมื่อไรก็ถอดได้
8. เทียบกับตัวเดิมที่ Ore เหมือนกันทุกบรรทัด: ความเร็วด้วย [`scale`](speed.md) และภาพด้วย `ore --script … --out …` ของทั้งสองตัวทีละ frame
   (tooling ของ Rune อยู่ใน debug build เท่านั้น). สิ่งที่มาจาก worker (logo, ผลค้น, notice) มาถึงคนละ frame ได้ทุกครั้งที่เล่น จึงเล่นตัวเดิมเทียบกับตัวมันเองด้วยก่อนเชื่อว่าต่าง

## ตัวที่ใช้อยู่

`a0fe85fd8` (`dev`, 2026-12-30). สิ่งที่ Ore ต้องอยู่กับมัน:

- **⌘Z บน Mac ไม่ถึง Ore** เมื่อ field ที่พิมพ์อยู่ไม่มีอะไรให้เอาคืน ([ไฟล์ที่เอาออกจากเมล](../writing/files.md))
- **`Select` ที่ปิดแล้วทิ้ง keyboard ไว้บนปุ่มของมัน** แม้ผู้ใช้กำลังพิมพ์อยู่ในช่องอื่นตอนที่คลิกเปิด ([#12956](https://github.com/anomalyco/rune/pull/12956) ย้าย keyboard ไปที่ตัวเลือกปัจจุบันทันทีที่เปิด).
  ที่ที่คำที่พิมพ์ต่อจะหลุดไปเป็นคำสั่งต้องคืนให้เอง: From ของ composer ทำแล้ว ([Composer](../writing/composer.md)). `the_from_menu_closes_to_where_the_person_was` เฝ้าเรื่องนี้

ที่ไม่ต้องอยู่กับมันแล้ว:

- **popover เคยถูกวาดทับ dialog** Ore จึงเคยบอกลำดับของทุกอย่างที่ลอยเอง. Rune แก้แล้ว ([#12929](https://github.com/anomalyco/rune/pull/12929)) และ Ore ถอดออกแล้ว.
  `a_question_lies_over_the_list_it_was_asked_from` ยังเฝ้าอยู่
- **สิ่งที่กำลังจางหายใน `memo` เคยค้างบนจอ** เมื่อที่ที่ถือมันถูกถอดออกในทันที แถวของ list จึงไม่อยู่ใน `memo`. Rune แก้แล้ว ([#13337](https://github.com/anomalyco/rune/pull/13337)):
  ลองใส่แถวใน `memo` แล้ว `what_a_row_loses_goes_with_its_list`, มือสุ่ม และ motion gate ผ่าน. ยังไม่ได้ใส่จริง ถ้าจะใส่ ทุกอย่างที่แถวแสดงและที่ปุ่มของมันถือไว้ต้องอยู่ใน hash ([ความเร็ว](speed.md))

เทียบกับ `9041fe224` ที่ใช้ก่อนหน้า:

- **ภาพ** — 152 scene ทั้งสว่างและมืด ทุก element อยู่ที่เดิม ต่างกันสองอย่าง: เมนูที่มีทั้งคีย์ลัดและเมนูย่อยแคบลงราว 25 ถึง 32 pt เพราะคีย์ลัดชิดขอบขวา ([#13565](https://github.com/anomalyco/rune/pull/13565))
  และบน Linux กับ Windows ตัวอักษร Inter เตี้ยลงเล็กน้อย เป็นรูปที่ออกแบบไว้ ไม่ถูก hint ยืดแล้ว ([#13544](https://github.com/anomalyco/rune/pull/13544))
- **ความเร็ว** — เท่าเดิม: วัด `scale` ทั้งสามชุดสลับกันสามรอบบน Linux ค่าที่ต่างเกินช่วงของตัวเดิมทุกรอบต่างกันไม่เกินราว 1 ms (เปิด mailbox อื่น 10.4 → 11.4 ms,
  เลื่อน list 4.5 → 4.4 ms, พิมพ์หนึ่งตัวในคำตอบ 5.3 → 5.5 ms)
- **คำเตือน `paint keep (scroll) … would have copied what differs: instances, atlas pages`** — ใหม่ พบสองครั้งในมือสุ่มสิบเท่า ทั้งคู่ตอน list กำลังเลื่อนไปหาฉบับที่สั่งเปิด. การตรวจนี้มีใน debug build
  เท่านั้น: มันบอกว่า release จะใช้ตัวอักษรของ frame ก่อนที่เลื่อนมา แทนที่จะวาดใหม่. จำนวนตัวอักษรและกรอบตรงกัน จึงน่าจะต่างแค่ความคมระดับเศษ pixel ระหว่างที่ยังเลื่อน (อนุมานจากสิ่งที่
  Rune ตรวจ ยังไม่ได้เทียบเป็นภาพ). คำเตือนแบบ `inherited state` มีเท่ากันในตัวเดิม
