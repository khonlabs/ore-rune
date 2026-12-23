---
sources:
  - crates/ore-webview/src
  - crates/ore-core/src/document/layout.rs
  - crates/ore-mime/src/document/original.rs
  - apps/desktop/src/app/web_pages.rs
---

# Original Layout (`ore-webview`, `app/web_pages`)

เกี่ยวข้อง: [Document](document.md), [หน้าเมลที่วาด](page.md)

**ยังไม่เปิดใช้บน main:** ฝั่ง app พร้อมแล้ว แต่ reader ยังไม่เรียก `ReaderHost::original` / `place_original` และยังไม่มีที่ให้เลือก `LayoutChoice`
ทุกฉบับจึงยังวาด. ข้างล่างคือสิ่งที่ส่วนที่มีอยู่ทำเมื่อถูกเรียก

เมลที่ออกแบบเป็นหน้า แสดงได้สองแบบ (`ore_core::document::Layout`): `Drawn` ที่ Ore วาดจาก `Document` และ `Original` ที่ web view ของ
ระบบจัดตามที่ผู้ส่งวาง (WKWebView บน macOS, WebView2 บน Windows). Linux ไม่มี web view ให้ใช้ (`SUPPORTED`) จึงวาดทุกฉบับ

- **เลือกแบบไหน (`LayoutChoice`)** — `Automatic` (ค่าเริ่ม) ใช้ `Original` เมื่อหน้าใหญ่เกินที่ Ore อ่านได้ครบ (`Document::approximations`:
  style, ชั้นของกล่อง หรือรูปถูกตัดออก) และไม่มีประวัติที่ถูกตัด นอกนั้นใช้ `Drawn` เพราะ Ore จัดหน้าแบบเดียวกับ browser แล้ว ([จัดหน้าเมล](layout.md)); `Original` และ `Drawn` บังคับทุกฉบับ. body ที่ไม่มีหน้าของตัวเองถูกวาดเสมอ
- **หน้าถูกทำให้ปลอดภัยก่อน** — `ore_mime::document::original` ทำบน worker ตาม `Look` ที่หน้าต่างอ่านอยู่ (สี, ตัวอักษร, โหลดรูปจากเว็บไหม);
  อ่านแบบอื่น = ทำใหม่. style ของ Ore อยู่ใน `@layer ore`
- **`WebPage` ล็อกไว้** — script ของหน้าไม่รัน, โหลดได้เฉพาะสิ่งที่ Ore ให้ผ่าน origin `ore-mail:` (หน้าเดียว + รูปจาก `Pictures` ของ app,
  CSP เป็น response header), ไม่ navigate, ไม่เปิด window, ไม่รับ drop
- **`PageEvent`** — script ของ Ore เองบอกขนาดของหน้า ลิงก์ที่กด และเมนูที่ขอว่าอยู่บนลิงก์หรือรูปไหน; ลิงก์ผ่านการตรวจเดียวกับหน้าที่วาด
  และเมนูเป็นเมนูเดียวกัน. รูปบอกมาเป็น address ของ Ore (`Origin::pictured` แปลงกลับเป็น `SourceId`) เพราะหน้าไม่เห็น content id
- **ขนาด** — web view สูงเท่าหน้า reader จึงเลื่อนมันไปกับข้อความ; pane แคบย่อหน้าลงได้ถึง `LEAST_FIT` (`zoom`)
- **ระหว่างรอ** — `OriginalView` บอก reader ให้แสดงแบบวาดจนหน้าจัดเสร็จ และตลอดไปเมื่อไม่มี web view ไหนแสดงได้
