---
sources:
  - crates/ore-core/src/adding/preset.rs
  - features/accounts/src/provider.rs
  - features/accounts/src/picker.rs
---

# ผู้ให้บริการที่ Ore รู้จัก (`adding::preset`)

เกี่ยวข้อง: [เพิ่ม account และ sign in ใหม่](adding.md), [คุยกับ mail server](connections.md)

สิบรายที่ผู้ใช้กรอกแค่ address กับรหัส: Ore รู้ server, ชนิดของรหัสและ username ให้แล้ว. หลังเพิ่มแล้วเป็น account IMAP ธรรมดา (`Provider::Imap`) ไม่มีอะไรเก็บว่ามาจาก preset;
ตอน Reconnect จำได้จากชื่อ server (`Preset::of`) จึงถามรหัสด้วยชื่อที่ผู้ให้บริการใช้. Gmail, iCloud Mail และ Outlook ไม่อยู่ในนี้เพราะมีทางของตัวเอง

## ที่ต่างจากรายอื่น

ค่าและที่มาของแต่ละรายอยู่ใน `preset.rs`. ทุกรายใช้ IMAP 993 TLS และ SMTP 465 TLS ด้วย address เต็มเป็น username ยกเว้นที่บอก:

- **Yahoo, AOL, Fastmail, Yandex, Mail.ru, Naver** รับเฉพาะ app password ไม่รับรหัสของ account. Fastmail แผน Basic ไม่มีให้สร้าง
- **QQ Mail, NetEase** เรียกมันว่า Authorization Code และให้ตอนเปิด IMAP ใน settings. ค่า server มาจากฐานของ Thunderbird ไม่ใช่เอกสารของเจ้าของ
- **Zoho, GMX** รับรหัสของ account เมื่อไม่ได้เปิด two-factor; ทั้งคู่ต้องเปิด IMAP ใน settings ก่อน
- **server แยกตาม domain** — Zoho: address ของ Zoho เองอยู่ `imap.zoho.com`, domain ที่คนเอามาอยู่ `imappro.zoho.com`; GMX: ของเยอรมนี ออสเตรีย และสวิตเซอร์แลนด์เป็นคนละบริการ (`gmx.net`);
  NetEase: 163, 126 และ yeah.net คนละเครื่อง. บรรทัด server ใต้ช่องจึงเปลี่ยนตาม address ที่พิมพ์
- **Zoho ที่เก็บ account ไว้ใน data center อื่น** (`.eu`, `.in` และอื่น ๆ) ใช้ชื่อ server อื่นที่ address บอกไม่ได้ → Edit Servers
- **Yandex** บอกให้ใช้ชื่อหน้า `@` กับบาง account → ลอง address เต็มก่อนแล้วจึงชื่อนั้น
- **Naver** ส่งทาง 587 STARTTLS และไม่ให้ app password จนกว่าจะเปิด 2-step verification
- **NetEase** ไม่ให้เปิดกล่องจนกว่า client จะบอกชื่อด้วยคำสั่ง `ID` ซึ่ง Ore ส่งหลัง sign in ทุกครั้งอยู่แล้ว

ยังไม่ได้ลอง sign in จริงกับรายใด: ค่าตรงตามเอกสาร และรายที่ผิดหรือเปลี่ยนไปแก้ได้ด้วย Edit Servers

## ที่ไม่ใส่

**Proton Mail** ไม่มี IMAP ให้ต่อจากภายนอก ต้องผ่าน [Bridge](https://proton.me/support/imap-smtp-and-pop3-setup) บนเครื่องเดียวกันซึ่งใช้ certificate ที่เซ็นเอง และ Ore ไม่ข้ามการตรวจ certificate ให้ใคร

## เพิ่มอีกราย

variant ใน `Preset`, ค่าใน `preset.rs` พร้อมลิงก์เอกสารของเจ้าของ แล้ว mark, คำอธิบาย และที่มาของรหัสใน `provider.rs`: compiler บอกทุกที่ที่ขาด. mark เป็นตัวอักษรบน tile เทา
(`ore_ui::widgets::letter_tile`) ไม่ใช่ logo เพราะ logo เป็นของเจ้าของและสีของมันขัดกับ[ระบบสี](../design/design-system.md)
