---
sources:
  - crates/ore-sync/src/graph.rs
  - crates/ore-sync/src/graph/testing.rs
---

# สิ่งที่ยังต้องถาม Outlook จริง

เกี่ยวข้อง: [Microsoft Graph](outlook.md), [อ่านเมลจาก Outlook](outlook-reading.md), [ส่งผ่าน Outlook](outlook-sending.md), [การถาม Microsoft Graph](outlook-api.md), [ของ Gmail](gmail-unknowns.md)

สิ่งที่เอกสารของ Microsoft ไม่ได้บอกหรือบอกสองอย่าง และ Ore ต้องเลือกว่าจะถือว่าอย่างไร. เทสต์ทั้งหมดคุยกับ Outlook ใน memory ซึ่งทำตามที่ถือไว้นี้ จึงพิสูจน์มันไม่ได้: ต้องลองกับ account จริงที่ทิ้งได้
ทั้ง Outlook.com และ Microsoft 365. ได้คำตอบแล้วย้ายไปไว้ในหน้าของเรื่องนั้น แก้ Outlook ใน memory ให้ตรง และลบข้อนั้นออกจากหน้านี้

## ส่ง

| ถาม | ลองอย่างไร | Ore ทำอย่างไร |
|---|---|---|
| `/send` กับ id ที่ส่งไปแล้ว | `/send` สองครั้ง ห่างกัน 0, 5, 60 s | ปฏิเสธ → ดูแล้วรู้ว่าไปแล้ว; ส่งซ้ำ → ไม่เกิด ตราบที่ GET บอกว่าไม่ใช่ draft แล้วภายใน 65 s |
| GET บอก bit `mfSubmitted` ของ draft ที่รับไว้แล้วแต่ยังไม่ย้ายไป Sent ไหม | `/send` เมลที่มีไฟล์ใหญ่ แล้ว GET พร้อม `Integer 0x0E07` ทุกครึ่งวินาที | บอก → รอ ไม่ส่งซ้ำ; ไม่บอก → เหลือแค่ 65 s เป็นหลักประกัน |
| Message-ID ใน Sent และที่ผู้รับเห็น | ส่งหาตัวเองที่บริการอื่น เทียบ header สามที่ | ใช้ของ Outlook เมื่อสำเนามาถึง |
| Message-ID ใน MIME ที่ใช้สร้าง draft อยู่ใน `internetMessageId` ของ draft ไหม | สร้างจาก MIME แล้ว `$filter=internetMessageId eq '<…>'` ใน Drafts | อยู่ → ลบ draft ที่คำตอบหายได้; ไม่อยู่ → draft นั้นค้างใน Drafts ให้ผู้ใช้ลบเอง (ไม่มีวันถูกส่ง) |

- **`X-Microsoft-Original-Message-ID`** อยู่บนสำเนาใน Sent ไหม เมื่อ Outlook เปลี่ยน Message-ID — ถือว่าอาจอยู่ และใช้จับคู่เมื่อมี
- **`X-Ore-Draft-ID`** ถูกเก็บไหม — ถือว่าไม่แน่ จึงรู้จักสำเนาจาก Message-ID ของครั้งที่ upload แทน
- **upload session นับใน 4 request พร้อมกันไหม** ทั้งที่ไปอีก host — ถือว่านับ จึงผ่านประตูเดียวกัน

## draft

- **`changeKey` หรือ body ของ draft ใหม่เปลี่ยนเองไหม** โดยไม่มีใครแตะ — ถือว่า `changeKey` เปลี่ยนได้ จึงดูว่า draft *พูดอะไร*. ถ้าเปลี่ยนเองช้ากว่าหนึ่งนาทีหลังสร้าง
  [สำเนาที่คำตอบหาย](draft-copies.md)จะดูเหมือนถูกเขียนต่อ: อย่างมากเหลือ draft ซ้ำ. ลอง: สร้าง draft จาก MIME แล้ว GET `changeKey,createdDateTime,lastModifiedDateTime` ที่ 0, 10, 60 s และหนึ่งวัน
- **`DELETE` ของ draft** ผ่าน Deleted Items หรือไป Recoverable Items เลย — ถือว่ากู้ได้ทั้งสองทาง

## เปลี่ยน

- **`move` ตอบอะไร** เมื่อเมลไม่อยู่, folder ไม่อยู่, หรืออยู่ปลายทางแล้ว — ถือว่าแยกไม่ออก จึงถามเมลตาม id
- **ย้ายไป `archive` ของกล่องที่ยังไม่มี Archive** สร้างให้ไหม — ถือว่าอาจไม่ แล้วสร้าง folder ชื่อ Archive เอง ซึ่ง Outlook อาจไม่นับเป็น Archive ของมัน
- **PATCH ตอบ `parentFolderId` ทุกครั้งไหม** — ไม่มีก็ถามเพิ่ม
- **ปิด `isReadReceiptRequested` ใน PATCH เดียวกับที่ทำเป็นอ่านแล้ว** ทันก่อน Exchange ส่ง receipt ไหม และยอมให้ปิดกับเมลที่ได้รับไหม — ถือว่าทัน; ไม่ยอมก็ทำเป็นอ่านแล้วอยู่ดี. ลอง: ขอ receipt จาก account อื่น แล้วเปิดเมลนั้นใน Ore
- **PATCH `0x1081`/`0x1080` ของเมลที่ได้รับ** ถูกเก็บและ Outlook วาดลูกศรไหม — ถือว่าอาจถูกปฏิเสธ ซึ่งไม่ถอนอะไร

## อ่าน

- **delta เอ่ยถึงการแก้ draft** ด้วย field ที่ขออยู่ไหม — ถือว่าเอ่ยเมื่อขอ `changeKey`
- **เก็บแล้ว undo ภายในรอบเดียว** ได้แค่ `@removed` ไหม — ถือว่าใช่ จึงถามตาม id เสมอ
- **อ่านแล้ว/ยังไม่อ่านขยับ `lastModifiedDateTime` ไหม** — ถือว่าไม่ (มัน[ไม่ขยับ change number](outlook-reading.md)) ตัวเลขยังไม่อ่านของ folder บอกแทน; อ่านหนึ่งฉบับพร้อมทำอีกฉบับเป็นยังไม่อ่านจึงอาจรอ full pass
- **สองฉบับในวินาทีเดียวกัน** list ตามลำดับไหน — ถือว่าลำดับไหนก็ได้ จึงอ่านทั้งวินาทีซ้ำ
