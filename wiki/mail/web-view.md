---
sources:
  - crates/ore-webview/src
  - crates/ore-core/src/renderer.rs
  - crates/ore-mime/src/document/original.rs
  - crates/ore-mime/src/document/css/declared/undrawn.rs
  - apps/desktop/src/app/web_pages.rs
  - apps/desktop/src/app/bodies/served.rs
  - features/reader/src/web_page.rs
---

# หน้าเมลใน web view (`ore-webview`, `app/web_pages`)

เกี่ยวข้อง: [Document](document.md), [หน้าเมลที่วาด](page.md), [Settings](../app/settings.md)

เมลที่ผู้ส่งออกแบบ แสดงได้สองทาง: Ore วาดเอง หรือ web view ของระบบแสดง (WKWebView บน macOS, WebView2 บน Windows). คนที่ใช้ Ore เลือกที่ Settings › General ›
Show designed mail with (`Renderer`)

- **Ore** (ค่าเริ่ม) — วาดทุกฉบับ: เปิดทันที, เลื่อน เลือก และ copy เป็นเนื้อเดียวกับหน้าต่าง, ไม่มี process เพิ่ม
- **Web View** — ทุกฉบับที่มีดีไซน์ (`Document::color_scheme` ไม่ใช่ `None`)
- **Automatic** — Ore วาด เว้นแต่ฉบับที่ Ore *รู้ตัว* ว่าวาดขาด (`Document::is_partial`): หน้าเกินขีดจำกัดของการอ่าน หรือขอ effect ที่ Ore ไม่วาด (`Undrawn`: `transform`,
  `writing-mode`, column, `text-shadow`, `outline`, `filter`, `clip-path`, `mask` …). กฎเป็นเรื่องที่ตรวจได้จากหน้าเอง ไม่ใช่การเดาจากหน้าตา ฉบับเดิมจึงได้ทางเดิมทุกครั้ง.
  ค่าที่ไม่ขออะไรจริง (`rotate(0deg)`) ไม่นับ เพราะเมลจำนวนมากใส่ไว้หลอก browser

Ore ทำเสมอ ไม่ว่าเลือกอะไร: เมลที่ไม่มีดีไซน์ (คำที่คนเขียนถึงกันใช้ตัวอักษรของผู้อ่าน), chat, คำแปล และการพิมพ์. Linux ไม่มี web view ให้ใช้ (`SUPPORTED`) จึงไม่มีตัวเลือกนี้

## หน้าถูกทำให้ปลอดภัยก่อน

- `document::original` เขียนหน้าใหม่บน worker จากตัวเขียนเดียวกับ [เมลที่ถูกห่อไป](document.md) แต่เก็บที่ทางของมัน (`position`, `transform`, margin ติดลบ) เพราะหน้าอยู่ในกรอบของตัวเอง
  ทับคำของใครไม่ได้. style ของ Ore อยู่ใน `@layer ore` จึงแพ้หน้าทุกข้อ เว้นที่เป็น `!important`
- ทำตาม `Look` ที่อ่านอยู่ (สี กระดาษ หมึก): หน้าต่างมืดลง = ทำใหม่ เพราะ media query ของหน้าถูกตอบไปแล้วตอนเขียน
- **script ของหน้าไม่รัน** สามชั้น: ตัวเขียนไม่เขียน script ออกมา, CSP เป็น response header ให้รันไม่ได้, และบน macOS ปิด JavaScript ของเนื้อหา. บน Windows ปิดไม่ได้ เพราะ WebView2 ปิด
  script ของ Ore ไปด้วย
- โหลดได้เฉพาะ origin `ore-mail:` คือหน้าเดียวกับรูปที่ app ตอบ (`Pictures`); ไม่ navigate, ไม่เปิดหน้าต่าง, ไม่ download, ไม่รับ drop, ไม่จำอะไรไว้ (incognito)
- **รูปจากเว็บผ่าน Ore เท่านั้น** ด้วยกฎเดียวกับหน้าที่วาด (`reader::loads_remote_images`): ที่ยังไม่อนุญาตถูกตอบว่าไม่มี และเมื่ออนุญาตแล้วหน้าโหลดใหม่ใน view เดิม. bytes ของรูปจากเว็บถูกเก็บไว้
  เฉพาะฉบับที่ web view แสดง (`Kept::serve`) คนที่ใช้ Ore วาดจึงไม่เสียอะไร; สลับมาใช้ web view กลางคันจึงโหลดรูปอีกครั้ง

## จากเปิดเมลจนเห็นหน้า (`web_pages/state.rs`)

`Preparing` → `Ready` → `Loading` → `Shown` หรือ `Unavailable` ที่ Ore วาดตลอดไป (หน้าสูงเกิน 16,000 point, process ของ web view ตาย, ทำหน้าไม่ได้)

- **ระหว่างรอ Ore วาดให้ก่อน** หน้าจึงไม่ว่างและไม่กระพริบ. Rune ไม่ใส่ host ที่มองไม่เห็นเลยลงหน้าต่าง และหน้าโหลดได้เมื่อ host อยู่ในหน้าต่างแล้ว จึงมีแถบสูง 1 point ของมันบนขอบบนของหน้าที่วาด
- **script ของ Ore (`page.js`) เป็นคนบอกขนาด**: ย่อหน้าให้พอดีความกว้างได้ถึง 0.6 เท่ากับที่ Ore วาด เกินนั้นเลื่อนข้างในตัวเอง. web view สูงเท่าหน้าเสมอ reader จึงเป็นคนเลื่อน
- **web view ลอยอยู่เหนือสิ่งที่ Rune วาดทั้งหมด** Rune จึงซ่อนมันเมื่อมี dialog และเจาะช่องให้เมนู. ขณะมีอะไรถามอยู่ (`shell::asking`) reader วางหน้าที่ Ore วาดไว้ข้างใต้ และ web view ไม่รับการกด
- ในบทสนทนายาวเก็บไว้แค่ 8 ฉบับล่าสุด เพราะแต่ละอันเป็น process ของตัวเอง
- เปิดไม่ได้เลย (Windows ที่ไม่มี WebView2) = บอกครั้งเดียว แล้ว Ore วาดทุกฉบับจนเปิดใหม่ โดยไม่เปลี่ยนสิ่งที่เลือกไว้

## สิ่งที่ทำบนหน้าเป็นของหน้าต่าง

web view กลืน mouse และคีย์ไปจาก Rune `page.js` จึงส่งกลับ (`PageEvent`) และ app ทำแบบเดียวกับที่ทำบนหน้าที่วาด:

- **ลิงก์** ผ่าน `follow_link` เดียวกัน จึงถูกถามเมื่อเสี่ยง; **คลิกขวา** ได้เมนูของข้อความ พร้อมเปิดและบันทึกรูปที่แนบมา
- **ล้อ mouse** เลื่อนบทสนทนา (`turn_wheel`): เป็นจังหวะเมื่อเป็นล้อ ตามนิ้วเมื่อเป็น touchpad. บน macOS หน้าที่ไม่ต้องเลื่อนข้างปล่อยล้อให้ Rune ตรง ๆ (`set_passes_scroll`)
- **คีย์** ที่หน้าไม่ได้ใช้เอง (copy, เลือกทั้งหมด, Tab, ขยายส่วนที่เลือก) ไปที่ `shell::on_key` และ keyboard กลับมาที่หน้าต่าง. คีย์บนแป้นไทยอ่านจากตำแหน่งของมัน (`keys::from_browser`).
  ⌘ บน Mac ไปที่ menu bar เองอยู่แล้ว
- **สามจุดของประวัติที่ตัดไว้** เป็น `<details>` ในหน้า จึงเปิดปิดเองโดยไม่ผ่าน reader

## ที่ต่างจากหน้าที่ Ore วาด

- การลากเลือกหยุดที่ขอบของหน้า ไม่ต่อไปข้อความถัดไป
- WebView2 ถูกสร้างบน UI thread (API ของมันบังคับ) เมลฉบับแรกที่เปิดหลังเริ่ม Ore จึงอาจหน่วงหน้าต่างชั่วครู่

test ทั้งหมดใช้ engine จำลอง (`Views`) และ `page.js` ลองใน Chromium; type-check ผ่านทั้งสอง target แต่ยังไม่ได้ลองบน macOS และ Windows จริง
