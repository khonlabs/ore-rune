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
4. `cargo check` ต้องไม่มี `Patch ... was not used` → `scripts/arch-check.sh` → `scripts/release/notices.sh` ของทั้งสามระบบ: `about.toml` ถือ checksum ของส่วนที่ยกมาจาก `LICENSE` และ
   `THIRD_PARTY_NOTICES.md` ของ Rune เปลี่ยนเมื่อไร release ล้มทั้งที่เทสต์ผ่าน
5. รันเทสต์ทั้ง workspace ใน debug: `debug_assert!` ของ Rune จับ bug ที่ release ผ่านไปเงียบ ๆ, motion gate (`shell/motion_tests.rs`) จับการเคลื่อนไหวที่
   เปลี่ยนไป และมือสุ่ม (`shell/wandering_tests.rs`) กดทุกอย่างที่คนกดได้ขณะที่ของเดิมยังเคลื่อนอยู่. แถวใน `ALLOW` ที่ชี้ชื่อ element ของ rune-kit ต้องตามชื่อใหม่
6. ปล่อยมือสุ่มให้นานขึ้น (ราวสามนาที): `ORE_RUNS=10 cargo test -p ore-desktop the_window_holds`
7. ลองถอดสิ่งที่ Ore ทำเพราะข้อจำกัดของ Rune (ข้างล่าง) แล้วรันเทสต์ที่เฝ้ามัน: ผ่านเมื่อไรก็ถอดได้
8. เทียบกับตัวเดิมที่ Ore เหมือนกันทุกบรรทัด: ความเร็วด้วย [`scale`](speed.md) และภาพด้วย `ore --script … --out …` ของทั้งสองตัวทีละ frame
   (tooling ของ Rune อยู่ใน debug build เท่านั้น). สิ่งที่มาจาก worker (logo, ผลค้น, notice) มาถึงคนละ frame ได้ทุกครั้งที่เล่น จึงเล่นตัวเดิมเทียบกับตัวมันเองด้วยก่อนเชื่อว่าต่าง

## ตัวที่ใช้อยู่

`53466eb6c` (`dev`, 2027-01-02). สิ่งที่ Ore ต้องอยู่กับมัน:

- **⌘Z บน Mac ไม่ถึง Ore** เมื่อ field ที่พิมพ์อยู่ไม่มีอะไรให้เอาคืน ([ไฟล์ที่เอาออกจากเมล](../writing/files.md))
- **`Select` ที่ปิดแล้วทิ้ง keyboard ไว้บนปุ่มของมัน** แม้ผู้ใช้กำลังพิมพ์อยู่ในช่องอื่นตอนที่คลิกเปิด ([#12956](https://github.com/anomalyco/rune/pull/12956) ย้าย keyboard ไปที่ตัวเลือกปัจจุบันทันทีที่เปิด).
  ที่ที่คำที่พิมพ์ต่อจะหลุดไปเป็นคำสั่งต้องคืนให้เอง: From ของ composer ทำแล้ว ([Composer](../writing/composer.md)). `the_from_menu_closes_to_where_the_person_was` เฝ้าเรื่องนี้

ที่ไม่ต้องอยู่กับมันแล้ว:

- **popover เคยถูกวาดทับ dialog** Ore จึงเคยบอกลำดับของทุกอย่างที่ลอยเอง. Rune แก้แล้ว ([#12929](https://github.com/anomalyco/rune/pull/12929)) และ Ore ถอดออกแล้ว.
  `a_question_lies_over_the_list_it_was_asked_from` ยังเฝ้าอยู่
- **สิ่งที่กำลังจางหายใน `memo` เคยค้างบนจอ** เมื่อที่ที่ถือมันถูกถอดออกในทันที แถวของ list จึงไม่อยู่ใน `memo`. Rune แก้แล้ว ([#13337](https://github.com/anomalyco/rune/pull/13337)):
  ลองใส่แถวใน `memo` แล้ว `what_a_row_loses_goes_with_its_list`, มือสุ่ม และ motion gate ผ่าน. ยังไม่ได้ใส่จริง ถ้าจะใส่ ทุกอย่างที่แถวแสดงและที่ปุ่มของมันถือไว้ต้องอยู่ใน hash ([ความเร็ว](speed.md))

เทียบกับ `a0fe85fd8` ที่ใช้ก่อนหน้า:

- **ภาพ** — 161 scene ทั้งสว่างและมืด ทุก element อยู่ที่เดิม และไม่มี pixel ไหนต่างเกิน 1 ใน 255 (นอกจากเส้นเวลาปัจจุบันของปฏิทิน ซึ่งขยับตามนาที). การเคลื่อนไหวที่เล่นด้วย `--script`
  (เลือกและเลื่อนเมล, composer เปิด, เลื่อนปฏิทินข้ามเดือน, ปิด Settings) ต่างกันไม่เกิน 2 ใน 255 ทุก frame
- **ความเร็ว** — เท่าเดิม: `scale` ทั้งสี่ชุดสลับกันสามรอบบน Linux ต่างกันไม่เกินที่ตัวเดิมต่างจากตัวมันเอง และ `scale_of_pages` ใต้ callgrind ใช้ 15,808 ล้านคำสั่งเทียบกับ 15,798 ล้าน (+0.06 %).
  รันตัวเดิมก่อนทุกรอบทำให้ตัวใหม่ดูช้าลงได้ถึงหนึ่งในเจ็ด: สลับว่าใครก่อน (เก่า ใหม่ ใหม่ เก่า) หรือนับคำสั่ง
- **ลิงก์บน Linux** — Rune ถาม portal `OpenURI` ก่อน `xdg-open` และรู้ว่าเปิดไม่สำเร็จ ([#13807](https://github.com/anomalyco/rune/pull/13807)). `Tx::open_url_then` จึงตอบว่าเปิดไม่ได้จริง
  ซึ่งรวมถึงเมื่อผู้ใช้กดยกเลิกหน้าต่างเลือก browser
- **คำเตือน `paint keep (scroll) … would have copied what differs: instances, atlas pages`** — ไม่มีผลที่ตาเห็น. มีใน debug build เท่านั้น และพบบ่อยขึ้น (ตัวเดิมพบเฉพาะในมือสุ่มสิบเท่า ตัวนี้มาทุกครั้งใน
  `the_keyboard_reaches_every_event_found_built_or_not`). มันบอกว่า release ใช้ตัวอักษรที่เก็บไว้คนละที่ใน atlas กับที่การวาดใหม่จะใช้ ไม่ใช่ตัวอักษรคนละรูป: เทียบหน้าต่างที่ copy
  (`Runtime::set_paint_keep_copies`) กับที่วาดใหม่ทุก frame ทีละ pixel ต่างกันไม่เกิน 1 ใน 255 ทั้งที่ 1x และ 2x และไม่ต่างเลยเมื่อต่อ `CpuPainter` ไว้. คำเตือนชนิดอื่นยังต้องดู
