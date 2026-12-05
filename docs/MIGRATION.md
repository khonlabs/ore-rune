# Migration: Ore (SwiftUI) → Ore (Rune)

แผนย้าย Ore จาก [khonlabs/Ore](https://github.com/khonlabs/Ore) (SwiftUI, macOS) มาเป็น Rust บน
[Rune](https://github.com/anomalyco/rune) ทีละ feature โดยไม่ยึดโครงสร้างเดิม: ทุก feature ออกแบบใหม่ให้
ง่าย ทดสอบได้ และขยายได้ แต่พฤติกรรมที่ผู้ใช้เห็นต้องครบเท่าเดิม (หรือดีกว่า)

สถานะ: ✅ เสร็จ · 🚧 กำลังทำ · ⬜ ยังไม่เริ่ม

## หลักการที่ใช้ทุก milestone

- **Local-first**: UI อ่านจาก `MailStore` ในหน่วยความจำ (O(1) ต่อแถว) เท่านั้น; disk และ network อยู่นอก UI thread
- **Intent ไม่ใช่ mechanics**: UI ส่ง `MailIntent` → store ทำ optimistic change + คืน `Undo` และ `Delta`
- **Delta เดียวไปทุกที่**: ทุกการเปลี่ยนของ store คืน `Delta` (อะไรเปลี่ยน) ให้ persistence เขียนเฉพาะส่วนนั้น
- **State machine ชัดเจน** สำหรับทุกอย่างที่มี phase (sync, outbox, composer, search, undo window)
- **Provider ไม่รู้จัก store, feature ไม่รู้จัก provider**: ภาษากลางคือ `ChangeSet` และ RFC 5322

## M1 — Mail domain (`crates/ore-core`) ✅

- [x] Account (provider, folders หรือ labels, address, display name, nickname, aliases, signature, reply sender)
- [x] Mailbox ต่อ account: role (Inbox, Flagged, Important, Drafts, Sent, Archive, All Mail, Junk, Trash, Custom), path ซ้อนกัน; role ที่ derived (Flagged, All Mail) ไม่มีใคร file เข้าไปได้
- [x] Message: from/to/cc/bcc/reply-to, Message-ID/In-Reply-To/References, flags (read, flagged, answered, forwarded, draft), อยู่ได้หลาย mailbox (label), attachments metadata; `Body` (text, html, plain) โหลดแยก
- [x] Threads (conversation) จาก provider hint + Message-ID/References ภายใต้ subject เดียวกัน; junk เข้า conversation ด้วย references ไม่ได้; reply ที่มาก่อน parent รวมครึ่งสองฝั่งเมื่อ parent มาถึง
- [x] Scope ของรายการ: All Inboxes, Flagged, All Sent, All Mail, mailbox เดียว — index แบบ incremental (ใหม่สุดก่อน + unread count) ไม่ scan ทั้ง mailbox
- [x] Batch intents: read, flag, archive, trash, junk, move to inbox, move, labels, delete forever — ตรวจทุกข้อความก่อนเปลี่ยน (ล้มหนึ่ง = ไม่เปลี่ยนเลย) และคืน `Undo` ที่ย้อนเฉพาะสิ่งที่ intent นั้นทำ
- [x] Search query: คำ, "วลี", -ไม่เอา, OR, from: to: cc: subject: filename: has:attachment is:unread/read/flagged/starred in: after:/before: (รวมปี พ.ศ.) newer_than:/older_than:
- [x] Search ในหน่วยความจำ (`Matcher`, `MailStore::search`): ไม่สนตัวพิมพ์/วรรณยุกต์ละติน, prefix จากต้นคำ, ไทยหาได้กลางคำ, `word_ranges` สำหรับ highlight

`Delta` สำหรับ persistence มาพร้อม M4 (ตอนนี้ `apply` คืน `Undo`)

## M2 — MIME (`crates/ore-mime`) ⬜

- [ ] Parser RFC 5322/2045/2047/2231: header folding, encoded words, address lists, params
- [ ] Transfer encodings: quoted-printable, base64; charsets รวม TIS-620/windows-874 และ UTF-8 ที่ไม่มี label
- [ ] Body layout: multipart/alternative, related (cid:), mixed, ส่วนที่อยู่หลังรูปหรือไฟล์
- [ ] Plain text จาก HTML (snippet + search), วันที่ RFC 5322, mailto: URL
- [ ] Builder: ข้อความใหม่, reply (quote ทุกบรรทัด, References), forward (ทั้งฉบับ), attachments, signature

## M3 — เนื้อหาเมล (HTML → Rune) ⬜

- [ ] HTML tokenizer + sanitizer (ไม่มี script, ไม่โหลด remote content โดยไม่ได้รับอนุญาต)
- [ ] Renderer: ย่อหน้า, หัวข้อ, ตัวหนา/เอียง, ลิงก์, รายการ, blockquote, pre, ตาราง, รูป cid:
- [ ] Remote content: อนุญาตทีละข้อความ, http → https
- [ ] Link risk: ลิงก์ที่ข้อความกับปลายทางไม่ตรงกันถามก่อนเปิด

## M4 — Persistence (`crates/ore-store`) ⬜

- [ ] SQLite (WAL) บน service thread, เขียน `Delta` แบบ write-behind
- [ ] โหลด snapshot ใน `on_ready`, body/attachment โหลดตามต้องการ (cache จำกัดขนาด)
- [ ] FTS5 trigram (หาคำไทยในคำยาวได้) + snippet ที่ match

## M5 — Mail UI 🚧

- [ ] Sidebar: smart mailboxes (มีแล้ว: All Inboxes/Flagged/All Sent/All Mail + section ต่อ account, folder ซ้อน, badge) (ลากเรียงได้), แต่ละ account (ยุบได้), unread badge, Outbox, footer
- [ ] Message list: แถว conversation, เลือกหลายแถว, คีย์ลัด, วันที่ (weekday สั้น), Load Older, empty/loading states
- [ ] Reader: conversation cards (มีแล้ว: ยุบ/ขยายทีละข้อความ, ผู้รับ, ไฟล์แนบ), header เต็ม, เนื้อหา, attachments (save/open + เตือนไฟล์เสี่ยง), action bar, Move to…, หลายข้อความ
- [ ] Notice + Undo (archive/trash/move), error ที่ dismiss ได้ (มีแล้ว: ⌘Z ย้อน intent ล่าสุด, notice แถบล่าง)
- [ ] Search: ช่องค้น, scope bar (All Mail / mailbox นี้), highlight คำที่ match, More Results
- [ ] Composer: To/Cc/Bcc + autocomplete, From (aliases), subject, rich text, signature, attachments, drafts, Undo Send, ถามก่อนปิด
- [ ] Settings: Theme, Reading, Sending (undo delay), Accounts, Notifications, Shortcuts
- [ ] Shortcuts: single-key (layout Ore / Gmail) ทำงานแม้ใช้ input source ไทย, ⌘ chords, เมนู
- [ ] Notifications เมลใหม่ + actions, unread badge บน Dock, mailto: / default mail app

## M6 — Sync + providers ⬜

- [ ] `MailProvider`/`MailSession` traits, `ChangeSet`, sync cursor
- [ ] Coordinator ต่อ account (state machine บน service thread): refresh, backfill, hints, offline/backoff
- [ ] Outbox: ส่งครั้งเดียวจริง (exactly-once), undo window, drafts sync, refused actions rollback
- [ ] Demo provider (in-memory server) สำหรับ dev/test
- [ ] IMAP/SMTP (TLS, STARTTLS, IDLE, CONDSTORE) + preset iCloud
- [ ] OAuth 2.0 PKCE + credential store ของ OS
- [ ] Gmail REST (history sync, labels, send-as aliases)
- [ ] Microsoft Graph (delta sync, batch, upload session)
- [ ] Server search, avatars

## M7 — Calendar ⬜

- [ ] Domain: civil date/time, time zones, RRULE + exceptions, occurrences, layout
- [ ] Store + sync + Google Calendar provider
- [ ] Views: day, week, month, year, schedule, mini month, search
- [ ] Event editor, details, RSVP, find a time, alerts, undo
- [ ] Invitation card ในเมล
