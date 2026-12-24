---
sources:
  - scripts/mail-servers.sh
  - crates/ore-sync/src/in_step.rs
  - crates/ore-sync/src/imap/real.rs
---

# ลองกับ mail server จริง และรอบที่สุ่ม (`scripts/mail-servers.sh`, `ore_sync::in_step`)

เกี่ยวข้อง: [IMAP](../sync/imap.md), [อ่านเมลจาก IMAP](../sync/imap-reading.md), [คุยกับ mail server](../accounts/connections.md), [สิ่งที่ขอ server](../sync/requests.md)

server ใน memory ที่เทสต์ใช้พูดอย่างที่เรา*คิด*ว่า server พูด จึงพิสูจน์ได้แค่ว่าโค้ดตรงกับความเข้าใจของเรา. ที่พิสูจน์ความเข้าใจนั้นมีสองอย่าง

## server จริงบนเครื่องนี้

`scripts/mail-servers.sh start` (Debian/Ubuntu ใน container ที่ทิ้งได้, เป็น root) ติดตั้งและเปิด Dovecot (IMAP, port 10993), Cyrus (IMAP, 11993: folder อยู่ใต้
`INBOX.`) และ Postfix (SMTP, 10465 TLS / 10587 STARTTLS; ส่งต่อเข้ากล่องของ Dovecot) ด้วย certificate ที่ทำขึ้นใหม่; `SSL_CERT_FILE` ให้ Ore เชื่อ certificate นั้น เทสต์จึงผ่าน
ทางเดียวกับของจริงทุกชั้นรวม TLS. `scripts/mail-servers.sh test` เปิดแล้วรันเทสต์ที่ต้องใช้มัน (`#[ignore]`, ชื่อมี `real`). สองตัวนี้ต่างกันพอให้เห็นว่าอะไรเป็นของ IMAP อะไรเป็นของ
server ตัวหนึ่ง: ลำดับ response, ตัวคั่นชั้น, namespace, `HIGHESTMODSEQ` ที่บอกเองหรือต้องขอ. ที่ไม่มีให้ลอง: iCloud, Yahoo, Exchange, Gmail และ API ทุกตัว

`imap::real` ให้สองตัวนี้ถือ folder กับเมลที่พิลึกเท่าที่คนและโปรแกรมทำได้ (`imap/real/awkward.rs`) แล้วเทียบว่าที่ list จากคำของ server ตรงกับที่อ่านได้จากเมลทั้งฉบับ.
ที่ server บอกได้ไม่ครบมีสามอย่าง ซึ่งเปิดเมลแล้วจึงเห็น: part ที่ซ้อนลึกกว่าที่ Ore ตามลงไป, multipart ที่ไม่มีอะไรแบ่ง และ header ยาวสองล้านตัวที่ Cyrus เก็บแค่ต้น.
อีกสองเทสต์ให้เครื่องอื่นทำงานพร้อมกัน: อ่าน mailbox ขณะที่มันถูกเปลี่ยนพันกว่าครั้ง (คำสั่งหนึ่งจึงเจอเมลที่เพิ่งหายหรือเพิ่งมากลางคำตอบ) แล้วต้องจบตรงกับ server และ watch ต้องได้ยิน
ทั้งเมลที่เข้า ที่อ่าน ที่ย้าย และดาวใน mailbox ที่มันไม่ได้รออยู่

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
