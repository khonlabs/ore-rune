---
sources:
  - crates/ore-sync/src/imap.rs
  - crates/ore-sync/src/imap/changing.rs
---

# เปลี่ยนและเก็บเมลบน IMAP (`imap::changing`)

เกี่ยวข้อง: [Session IMAP](imap.md), [อ่านเมลจาก IMAP](imap-reading.md), [สิ่งที่ขอ server](requests.md), [สำเนาของ draft บน server](draft-copies.md), [ส่งผ่าน SMTP](smtp-sending.md)

สิ่งที่ผู้ใช้ทำกับเมลไปถึง server ทีละ call ซึ่งทำซ้ำได้โดยไม่เกิดสองครั้ง: connection หลุดก่อนได้คำตอบเมื่อไรก็ได้

## ทำ call (`changing`)

ทีละ mailbox; mailbox ที่หายไป → `Gone`; ชื่อใต้ UIDVALIDITY เก่า → `Elsewhere` ทำเมื่อ[รู้ชื่อใหม่](names.md) เว้นการลบ ซึ่งเลิก (RFC 4549 §4.1: เลขเดิมอาจเป็นเมลอื่น); server ปฏิเสธ
ทั้ง command เพราะเมลบางฉบับถูกลบหรือย้ายจากที่อื่นไปแล้ว (Dovecot, iCloud: "no longer exist") → ดูว่าฉบับไหนยังอยู่แล้วทำเฉพาะนั้น
(`on_those_there` ถาม flag ของแต่ละฉบับ ไม่ใช่ SEARCH ซึ่ง[ยังเจอฉบับที่ไม่มีแล้ว](imap-reading.md); อยู่ครบ = ปฏิเสธจริง, ไม่เหลือ = เสร็จแล้ว): ไม่งั้นหนึ่งฉบับที่หายทำให้ทุกฉบับที่เลือกเด้งกลับ; keyword ที่ mailbox
ไม่เก็บ (`PERMANENTFLAGS`: `$Forwarded` บน iCloud) ไม่ขอ; flag ของระบบที่มันไม่เก็บ (`allowed`; RFC 3501 §7.1 — `\*` พูดถึง keyword เท่านั้น)
และการย้ายหรือลบออกจาก mailbox ที่ไม่เก็บ `\Deleted` ปฏิเสธที่นี่ก่อนขอ: mailbox ที่คนอื่นแชร์ให้อ่านอย่างเดียว (ACL) บน Dovecot ตอบ OK
ให้ STORE และ UID EXPUNGE แล้วไม่ทำอะไร ดาวและเมลที่ลบจึงดูเหมือนสำเร็จที่นี่ทั้งที่ server ไม่มี (Cyrus ตอบ `NO Permission denied` ตรง ๆ); STORE +/− flag แล้วย้ายเมื่อ `Refile::To` มีที่เดียว (labels/หลายที่ = Refused); ชื่อใหม่จาก COPYUID (UIDPLUS), ไม่มี = [ค้น](names.md); ไม่มี MOVE = COPY แล้วลบ (`copy_over`): server ไม่ยอมลบต้นฉบับ → ลบสำเนาคืนแล้วปฏิเสธ
(RFC 6851 §3.3: อยู่ที่เดียว ไม่ใช่สองที่); ติด `\Deleted` แล้วแต่ยังไม่ EXPUNGE = ย้ายแล้ว. ลองซ้ำ (`tries > 1` หรือ connection หลุดกลางทาง) หาสำเนาที่ครั้งก่อนทำไว้
ด้วย Message-ID และขนาด (SEARCH HEADER หาแค่ text ข้างใน จึงตรวจ id ทั้งตัวของทุกอันที่เจอ; ขนาดแยกสำเนาจากเมลอื่นที่ id เดียวกัน
เช่นเมลที่ส่งถึงตัวเองใน Inbox กับใน Sent; สำเนาหนึ่งคู่กับต้นฉบับเดียวตลอด call ไม่ว่าต้นฉบับอยู่ mailbox ไหน: `Copies`) จึงไม่ copy
ซ้ำและไม่ลบต้นฉบับที่ไม่มีสำเนาจริง; DeleteForever = `\Deleted` + UID EXPUNGE เฉพาะที่ขอ

## draft

APPEND ลง Drafts (ไม่มีก็สร้าง) พร้อม flag + `\Draft` ลงวันที่ที่ save; ชื่อจาก APPENDUID, ไม่มี → เมลใหม่สุดที่ Message-ID ตรงกัน;
ลองซ้ำ (connection หลุดหลัง APPEND หรือ `tries > 1`) → หาด้วย Message-ID ใน Drafts ก่อน: เก็บไว้แล้วก็ไม่ APPEND อีก; สำเนาที่มันแทนถูกลบทีหลังด้วย `perform`
ของมันเอง ไม่ได้ลบในการเก็บ ลบไม่ได้จึงไม่ทำให้การเก็บล้ม; ใหญ่กว่าที่ server รับ (APPENDLIMIT, ดู
[คุยกับ mail server](../accounts/connections.md)) → `Refused` ก่อน upload เหมือนสำเนาใน Sent
