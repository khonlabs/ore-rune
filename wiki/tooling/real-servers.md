---
sources:
  - scripts/mail-servers.sh
  - crates/ore-sync/src/in_step.rs
  - crates/ore-sync/src/smtp/real.rs
---

# ลองกับ mail server จริง และรอบที่สุ่ม (`scripts/mail-servers.sh`, `ore_sync::in_step`)

เกี่ยวข้อง: [IMAP](../sync/imap.md), [คุยกับ mail server](../accounts/connections.md), [สิ่งที่ขอ server](../sync/requests.md)

server ใน memory ที่เทสต์ใช้พูดอย่างที่เรา*คิด*ว่า server พูด จึงพิสูจน์ได้แค่ว่าโค้ดตรงกับความเข้าใจของเรา. ที่พิสูจน์ความเข้าใจนั้นมีสองอย่าง

## server จริงบนเครื่องนี้

`scripts/mail-servers.sh start` (Debian/Ubuntu ใน container ที่ทิ้งได้, เป็น root) ติดตั้งและเปิด Dovecot (IMAP, port 10993), Cyrus (IMAP, 11993: folder อยู่ใต้
`INBOX.`) และ Postfix (SMTP, 10465 TLS / 10587 STARTTLS; ส่งต่อเข้ากล่องของ Dovecot) ด้วย certificate ที่ทำขึ้นใหม่; `SSL_CERT_FILE` ให้ Ore เชื่อ certificate นั้น เทสต์จึงผ่าน
ทางเดียวกับของจริงทุกชั้นรวม TLS. `scripts/mail-servers.sh test` เปิดแล้วรันเทสต์ที่ต้องใช้มัน (`#[ignore]`, ชื่อมี `real`). สองตัวนี้ต่างกันพอให้เห็นว่าอะไรเป็นของ IMAP อะไรเป็นของ
server ตัวหนึ่ง: ลำดับ response, ตัวคั่นชั้น, namespace, `HIGHESTMODSEQ` ที่บอกเองหรือต้องขอ. เมลที่ส่งผ่าน Postfix ทั้งสอง port (`smtp/real`) ต้องถึงกล่อง
ของผู้รับทุกคนฉบับเดียวตรงทุก byte และไม่บอกชื่อผู้รับ Bcc. ที่ไม่มีให้ลอง: iCloud, Yahoo, Exchange, Gmail และ API ทุกตัว

## รอบที่สุ่ม

`in_step::ends_in_step` ให้อะไรก็ได้เกิดกับ account หนึ่งตามลำดับที่สุ่ม: ผู้ใช้อ่าน ติดดาว ย้าย ลบ undo ที่นี่, เครื่องอื่นทำอย่างเดียวกันที่ server, เมลเข้า, connection ขาดที่คำไหนก็ได้
(คำสั่งหายระหว่างไป หรือทำแล้วแต่คำตอบหาย: `flaky`), worker หาย, เวลาผ่านไป. แล้วปล่อยให้ทุกอย่างนิ่ง และตรวจสี่ข้อที่ต้องจริงเสมอ:

- ที่แสดงที่นี่คือที่ server มี: ทุกฉบับ ฉบับละหนึ่ง ใต้ชื่อเดียวกัน ที่เดียวกัน flag เดียวกัน
- สิ่งที่ผู้ใช้ทำกับเมลเป็นคนสุดท้าย (ไม่มีใครแตะหลังจากนั้น) คือที่ server มี
- ไม่มีเมลหาย และไม่มีฉบับไหนกลายเป็นสอง
- ไม่มีอะไรค้างรอถาม server

server ใดก็ใช้ได้ที่มองและเปลี่ยนจากข้างนอก Ore ได้ (`Elsewhere`): IMAP ทุกตัวใช้ตัวเดียวกัน (`in_step/imap`) ซึ่งคุยผ่าน connection ของตัวเองแบบเครื่องอื่น. รอบที่จบผิดบอก seed และ
ทุกอย่างที่เกิดในนั้น; `ORE_RUNS=20 cargo test -p ore-sync --lib in_step` รันมากขึ้นยี่สิบเท่าเพื่อหาของที่หายาก. Gmail และ Outlook มีรอบสุ่มของตัวเอง (`gmail/tests/in_step.rs`,
`graph/tests/in_step.rs`) เพราะสิ่งที่ต้องตรวจที่นั่นเป็นของมันเอง: label ต่อ conversation, history ที่ลืม, folder ที่เกิดและหาย

draft มีรอบของตัวเองบน IMAP (`in_step/imap/drafts`): เขียน save ปิด ทิ้ง ติดดาว ลง Trash ที่นี่ และเขียนต่อ ลบ ที่เครื่องอื่น ใต้ทางที่ขาดแบบเดียวกัน. จบแล้วแต่ละฉบับอยู่บน server
หนึ่งเดียวตามที่เขียนล่าสุด ที่ทิ้งหรือส่งแล้วไม่เหลือ และที่เขียนจากเครื่องอื่นไม่หาย
