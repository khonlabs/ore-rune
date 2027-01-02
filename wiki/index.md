# Ore wiki

ความรู้เกี่ยวกับ Ore ที่อ่านจากโค้ดตรง ๆ ไม่ได้ หรืออ่านแล้วต้องประกอบเอง: เหตุผล กฎที่ต้องจริงเสมอ และสิ่งที่ข้ามหลาย crate. อ่านหน้านี้ก่อน แล้วเปิดเฉพาะหน้าที่เกี่ยวกับงาน. วิธีดูแล wiki อยู่ใน [AGENTS.md](../AGENTS.md) และประวัติการดูแลอยู่ใน [log.md](log.md)

## Architecture

- [หลักการและชั้น dependency](architecture/overview.md) — เพิ่งมาเริ่มที่นี่: อ่านโค้ดตามลำดับไหน จะแก้อะไรเริ่มที่ไหน หลักห้าข้อของ Ore และ crate ไหน depend อะไรได้
- [แผนที่ crate](architecture/crates.md) — แต่ละ crate และโฟลเดอร์มีไว้ทำอะไร
- [Feature pattern](architecture/features.md) — `*Host` trait + `view`, state machine และขั้นตอนเพิ่ม feature
- [Data flow](architecture/data-flow.md) — การอ่าน เขียน ส่ง บันทึก งานนอก UI thread การเคลื่อนไหว และ sync ไหลอย่างไร

## Mail

- [Mail format](mail/format.md) — `ore-mime`: อ่านและสร้าง RFC 5322/MIME แบบ lenient และ linear, โดเมน IDN
- [เมลที่ผู้ส่งเขียนผิด](mail/careless-senders.md) — ใครส่งเมลไม่ตรง RFC อย่างไร และ Ore อ่านมันอย่างไรโดยไม่มีไฟล์หาย
- [Document](mail/document.md) — HTML ในเมล → `Document` ที่แสดงได้อย่างปลอดภัย: สิ่งที่อ่านจาก HTML/CSS ลิงก์ เบอร์โทร
- [จัดหน้าเมล](mail/layout.md) — `ore-layout`: วางทุกอย่างบนหน้าเมลแบบ browser, หน้าที่กว้างเกิน และวิธีเทียบกับ Chromium เมื่อเมลวาดผิด
- [หน้าเมลที่วาด](mail/page.md) — `ore-page` วาดหน้าที่จัดแล้ว, การโหลด body และรูปใน app, ขีดจำกัดของ request ไปเว็บ
- [หน้าเมลใน web view](mail/web-view.md) — ใช้ web view ของระบบแทนการวาด: เลือกเมื่อไร Automatic ตัดสินอย่างไร และทำให้ปลอดภัยอย่างไร
- [Conversation](mail/conversation.md) — การ์ดของแต่ละข้อความ พับ/ขยาย header และเนื้อหาที่ตัด
- [Chat](mail/chat.md) — อ่าน conversation เป็น bubble, `fresh` ตัดประวัติและ signature, transcript
- [Avatars](mail/avatars.md) — logo ของผู้ส่ง: domain ไหนถามได้ ถามเมื่อไร และจำนานแค่ไหน
- [ไฟล์แนบ](mail/attachments.md) — ชื่อไฟล์ที่ปลอดภัย การเปิด บันทึก และพิมพ์ ไฟล์เสี่ยง
- [ค้นหาเมลในเครื่อง](mail/search.md) — ช่องค้น operator แบบ Gmail, filter และ excerpt
- [แท็บของ Inbox](mail/inbox-tabs.md) — หมวด Primary/Promotions/… เดาหรืออ่านจาก Gmail อย่างไร และการจัดผู้ส่งเอง
- [เลือกเมล](mail/selection.md) — state machine ของแถวที่เลือก, reader ที่ตามไป และ context menu
- [จัดการเมล](mail/triage.md) — toolbar, `Command`, Move to, Label as, ปุ่มของแถว, Delete Forever และคีย์เดี่ยว
- [สำเนาของข้อความเดียวกัน](mail/message-copies.md) — ข้อความเดียวหลายฉบับใน account เดียว และ list แบบ conversation
- [Snooze, Mute, Filters, Block, Unsubscribe](mail/snooze-mute-filters.md) — สิ่งที่ทำให้เมลเงียบหรือกลับมาทีหลัง แบบ Gmail
- [คำเชิญในเมล](mail/invitations.md) — การ์ดของเมลที่มีไฟล์ปฏิทิน และการตอบบนปฏิทิน

## Sync

- [สิ่งที่ server มี](sync/server-copy.md) — ชื่อบน server, scope, cursor, `ChangeSet` และเมลที่ server บอกเข้ามาที่นี่อย่างไร
- [เมลที่ยังไม่รู้ชื่อ](sync/names.md) — ย้ายแล้ว server ไม่บอกชื่อใหม่ หรือ mailbox เรียกทุกฉบับใหม่: รอ ค้น และรู้จักกันจากอะไร
- [สำเนาของ draft บน server](sync/draft-copies.md) — สำเนาไหนเป็นของ draft ไหน, ใครแก้หรือส่งจากที่อื่น และที่ upload ทิ้งไว้
- [เมลที่อาจไม่ตรงกับ server](sync/in-doubt.md) — สิ่งที่ sync อาจพลาด: survey ของทั้ง account, เมลที่การค้นนำมา และการอ่านใหม่ทีละชุด
- [สิ่งที่ขอ server](sync/requests.md) — การเปลี่ยนแบบ local-first: แสดงทันที ขอทีหลัง ถูกปฏิเสธแล้วย้อน
- [รอบของ sync](sync/passes.md) — state machine ที่เมลและปฏิทินใช้ร่วม: ถามเมื่อไร ส่งก่อนอ่าน การล้มและหยุดพัก
- [Sync ต่อ account](sync/account-sync.md) — สิ่งที่รอบของเมลทำเอง, `Session`, `Transport`, `Watch`, demo server
- [Gmail API](sync/gmail.md) — session ของ Gmail: label, การเปลี่ยนสถานะ ย้าย ลบ, ค้น และ Gmail ใน memory ที่ใช้ทดสอบ
- [อ่านเมลจาก Gmail](sync/gmail-reading.md) — history พูดแค่ไหน, cursor, ตามให้ทันเมื่อ history หาย, survey และรู้ว่าอะไรเปลี่ยน
- [ส่งผ่าน Gmail](sync/gmail-sending.md) — ส่ง, draft, conversation ของคำตอบ และ send-as
- [การถาม Gmail API](sync/gmail-api.md) — คำตอบของ Google แปลว่าอะไร, quota ที่แบ่งกันทั้ง account และ batch
- [Microsoft Graph](sync/outlook.md) — session ของ Outlook: เมลกับ draft เป็นอย่างไรที่นั่น และการเปลี่ยนสถานะ ย้าย ลบ
- [อ่านเมลจาก Outlook](sync/outlook-reading.md) — delta พูดแค่ไหน, folder, รู้ว่าอะไรเปลี่ยน, survey และค้นด้วย KQL
- [ส่งผ่าน Outlook](sync/outlook-sending.md) — ทุกฉบับเป็น draft ที่มีชื่อก่อนส่ง, ไปหรือยังรู้จากชื่อ และไฟล์ใหญ่
- [การถาม Microsoft Graph](sync/outlook-api.md) — ประตูที่จำกัด request, batch, และคำตอบของ Graph แปลว่าอะไร
- [สิ่งที่ยังต้องถาม Outlook จริง](sync/outlook-unknowns.md) — ที่เอกสารของ Microsoft ไม่ได้บอก Ore ถือว่าอย่างไร และลองกับกล่องจริงอย่างไร
- [IMAP](sync/imap.md) — session ของ IMAP: connection, error แปลว่าอะไร และ mailbox ไหนเป็นอะไร
- [อ่านเมลจาก IMAP](sync/imap-reading.md) — cursor, CONDSTORE, mailbox ที่ข้ามได้, `\Deleted` และการ list โดยไม่อ่านทั้งฉบับ
- [เปลี่ยนและเก็บเมลบน IMAP](sync/imap-changing.md) — flag, ย้าย, ลบ และ draft ที่ทำซ้ำได้โดยไม่เกิดสองครั้ง
- [ค้นบน IMAP](sync/imap-search.md) — คำค้นของ Ore เป็น key ของ IMAP อย่างไร วัน charset และไฟล์
- [เฝ้าดู IMAP](sync/imap-watching.md) — IDLE ที่ Inbox และ STATUS ที่อื่น
- [ส่งผ่าน SMTP](sync/smtp-sending.md) — เมื่อไรเมลไปแล้วแน่ ไม่ได้ไปแน่ หรือไม่มีใครรู้, คำตอบของ server แปลว่าอะไร และสำเนาใน Sent
- [Gmail ผ่าน IMAP](sync/gmail-imap.md) — Gmail ด้วย app password: label, ย้ายเข้าออก Trash/Spam, draft และ watch
- [สิ่งที่ยังต้องถาม Gmail จริง](sync/gmail-unknowns.md) — ที่เอกสารของ Google ไม่บอก Ore ถือว่าอย่างไร และตรวจได้อย่างไร
- [Sync ในหน้าต่าง](sync/in-the-app.md) — worker และ timer ใน app, provider ต่อ account, watch, demo และเครื่องหมายใน sidebar
- [ดาวน์โหลดเมลทั้งฉบับ](sync/downloads.md) — ใครได้ก่อน, ฉบับยาวถูกแซงได้, อ่านใหม่, ดึงล่วงหน้า และเมลที่มาเองเมื่อกลับมา online
- [เมลเก่า: Load Older](sync/older-mail.md) — list ที่ไม่มีท้าย: ขอตามวันที่ล่วงหน้า, อ่าน Gmail ทีละ label, ที่ว่างของแถวที่จะมา
- [ค้นบน server](sync/server-search.md) — ค้นข้าม account ทีละ part, frontier และการแปล query ของแต่ละ provider
- [Conversation ที่เหลือจาก server](sync/rest-of-conversation.md) — เปิด conversation แล้วถาม server ครั้งเดียวว่ามีฉบับอื่นไหม
- [เมลใหม่](sync/new-mail.md) — เมลไหนควรแจ้งเตือน, สรุปเป็นชุด, ปุ่มใน notification และการขออนุญาต

## Accounts

- [Accounts](accounts/accounts.md) — แก้ เรียง และลบ account
- [เพิ่ม account และ sign in ใหม่](accounts/adding.md) — sheet ของแต่ละ provider: ลองก่อนแล้วจึงเก็บ
- [รหัสผ่าน](accounts/passwords.md) — secret ใน keychain ของระบบ และการลืมที่ต้องทำจนสำเร็จ
- [Sign in ผ่านเว็บ](accounts/web-sign-in.md) — OAuth 2.0 + PKCE ผ่าน loopback, client ของ Ore ที่ Microsoft
- [client ที่ Google](accounts/google-clients.md) — สามทางเข้า Gmail, client ของผู้ใช้เอง และของ founder ที่ปิดผนึกด้วย code
- [ผู้ให้บริการที่ Ore รู้จัก](accounts/providers.md) — server และรหัสของ Yahoo, Zoho, GMX และรายอื่นที่ผู้ใช้ไม่ต้องกรอกเอง
- [คุยกับ mail server](accounts/connections.md) — TLS, IMAP client และ SMTP client

## Storage

- [เมลบน disk](storage/database.md) — journal, SQLite, disk thread, ค้นใน body, Ore ตัวเดียวต่อไฟล์ และการลบไม่ให้เหลือร่องรอย
- [schema ของไฟล์เมล](storage/schema.md) — แต่ละตารางและ column เก็บอะไร มาจาก migration ไหน และทำไม

## Writing

- [ตอบและส่งต่อ](writing/answers.md) — คำตอบไปหาใคร จาก address ไหน หัวเรื่อง quote และ forward
- [เขียนเมล: เนื้อหาและ draft](writing/drafts.md) — รูปแบบข้อความ คำถามก่อนส่ง `mailto:` Drafts ใน store และการ upload
- [Draft ที่เขียนที่อื่น](writing/drafts-elsewhere.md) — เริ่มจาก Gmail หรือโทรศัพท์แล้วเขียนต่อที่นี่: อะไรไปต่อ อะไรไม่ได้ และเมื่อไรแทนต้นทาง
- [ไฟล์ในข้อความ](writing/files.md) — แนบอย่างไร ข้อความหนักเท่าไร และแต่ละบริการรับได้เท่าไร
- [รูปในเนื้อความ](writing/pictures.md) — วางรูปจากที่ไหนได้ คลิกเพื่อเปลี่ยนขนาด และรูปแบบไหนเอามาไม่ได้
- [Composer](writing/composer.md) — dock และที่ของ composer, คำตอบใต้ conversation, สิ่งที่ถาม, คีย์ และช่องผู้รับ
- [เก็บ ส่ง ปิด และเอากลับ](writing/leaving.md) — autosave, อะไรทำให้ยังส่งไม่ได้, การปิดและออกจาก Ore, Undo Send กลับมาที่เดิม
- [ส่งเมล](writing/sending.md) — server แต่ละแบบรับเมลอย่างไร, account ละอย่างเดียว, disk ก่อน server, การลองใหม่ และ test ที่พิสูจน์ว่าไปครั้งเดียว
- [เมลที่อาจไปแล้ว](writing/outbox-phases.md) — `Phase` ของ outbox, คำตอบที่ไม่มา และ Ore ถูกปิดหรือไฟดับตรงไหนแล้วเปิดใหม่เป็นอย่างไร
- [สำเนาใน Sent](writing/sent-copies.md) — ตัวแทนที่นี่ สำเนาบน server ใครเก็บ และ draft ที่ฉบับซึ่งไม่ส่งแล้วทิ้งไว้
- [บอกผู้ใช้ว่าเมลไปถึงไหน](writing/departures.md) — บอกอะไรเมื่อไรจนเมลไป และเมื่อไรที่ค้างไว้หรือเงียบ
- [Outbox](writing/outbox.md) — รายการของเมลที่ยังไม่ไปและ draft ที่ไม่ได้ save: แต่ละแถวบอกอะไรและให้ทำอะไร
- [ตั้งเวลาส่ง](writing/scheduling.md) — ตั้งใน Ore และเมลที่ตั้งไว้บน Gmail

## Calendar

- [Event](calendar/events.md) — domain ของปฏิทิน: ตัวตน, เวลาและ zone, occurrence, layout, เวลาว่าง และสิทธิ์
- [การซ้ำของ event](calendar/recurrence.md) — กฎ RRULE เป็นวันและเวลาจริง, ตัด series, ย้ายทั้ง series และการซ้ำเป็นคำ
- [iCalendar และคำเชิญ](calendar/icalendar.md) — อ่านไฟล์ .ics ที่คนอื่นเขียน, zone ของมัน และคำเชิญอยู่ตรงไหนบนปฏิทิน
- [แก้ปฏิทิน](calendar/changing-events.md) — `CalendarStore`, คำขอถึง service, intent กับ scope ของ series และ Undo
- [Event ที่กำลังเขียน](calendar/drafts.md) — `Draft`, การซ้ำแบบของผู้ใช้, หาเวลา และคนที่แขกอาจเป็น
- [แก้ทั้ง series](calendar/series-changes.md) — สิ่งที่เกิดกับ instance ที่แก้หรือลบแยกเมื่อ series เปลี่ยน ที่ Google และใน Ore
- [Sync ปฏิทิน](calendar/sync.md) — `CalendarSession`, สิ่งที่คำตอบของ service ทำกับ store, demo และ worker ใน app
- [รอบของ sync ปฏิทิน](calendar/sync-passes.md) — ปฏิทินไหนถูกอ่านเมื่อไร และสิ่งที่ผู้ใช้ขอระหว่างทางอยู่ตรงไหนของรอบ
- [Google Calendar API](calendar/google-calendar.md) — การแปล event และคำขอไปมาระหว่าง Ore กับ Google Calendar
- [หน้าของปฏิทิน](calendar/views.md) — Day, Week, Month, Year, Schedule, สีของ event และ header
- [Month และ Year ที่เลื่อนไปไม่สิ้นสุด](calendar/scrolling.md) — `Strip`, หน้าที่ตามการเลื่อน, ล้อเมาส์แต่ละแบบ และการลากข้ามสัปดาห์ที่เลื่อนผ่าน
- [ความเร็วของปฏิทิน](calendar/speed.md) — วาดเฉพาะส่วนที่เปลี่ยน, การเลื่อนที่แค่ขยับภาพเดิม, หน่วยความจำของ event และตัวเลขก่อนหลัง
- [ค้น คีย์ และตั้งค่าของปฏิทิน](calendar/finding-and-settings.md) — ค้นที่นี่และที่ service, กฎของคีย์, Calendar Settings, Add Calendar และ Go to Date
- [Event ในหน้าต่าง](calendar/event-details.md) — รายละเอียด, สิ่งที่ทำได้, เมนู, Copy/Paste, คำถามก่อนเปลี่ยน และการลาก
- [Quick Event](calendar/quick-event.md) — event ใหม่จากประโยคเดียว: คำไหนบอกเวลา คำไหนอยู่ในชื่อ ทั้งอังกฤษและไทย
- [Editor ของ event](calendar/editor.md) — เพิ่มและแก้ event, Custom repeat, คำแนะนำแขก และ Find a Time
- [แจ้งเตือนก่อน event](calendar/alerts.md) — reminder ไหนถึงเวลาเมื่อไร, Snooze และการเก็บคืน

## App

- [แท็บและ pane](app/workspace.md) — model ของแท็บ, ความกว้างของ pane และ pane ที่ไม่มีที่
- [Sidebar และ preferences](app/sidebar.md) — สิ่งที่ผู้ใช้จัดใน sidebar และที่เก็บ preferences
- [Settings](app/settings.md) — `Choices`, ไอคอนของ app, default mail app และ panel
- [คีย์ลัด](app/shortcuts.md) — ตารางคีย์, คีย์ที่ผู้ใช้ตั้งเอง, คีย์ไหนชนกัน และหน้าต่างอ่านคีย์ตามลำดับไหน
- [Menu bar](app/menu-bar.md) — เมนูของ Mac จากตารางคีย์เดียวกัน
- [Notices](app/notices.md) — บอกว่าทำอะไรไป พร้อม Undo และอะไรผิดพลาด
- [ออกจาก Ore](app/quitting.md) — สิ่งที่ต้องเสร็จก่อนปิด สิ่งที่ผู้ใช้เห็นระหว่างรอ และเมื่อระบบไม่รอ
- [อัปเดต Ore](app/updates.md) — feed ที่ sign แล้ว และการใส่ update ต่อ OS
- [ผู้ช่วย AI](app/assistant.md) — BYOK, request ต่อ provider, สรุป, แปล, เขียน และเขียนแบบฉัน
- [แชตกับผู้ช่วย](app/assistant-chat.md) — แชตข้างเมล, เมลและไฟล์เป็น context, ประวัติ และ streaming

## Design

- [Design system](design/design-system.md) — grid, สี, surface, ตัวอักษร, motion, contrast และ widget ของ `ore-ui`

## Tooling

- [Release](tooling/release.md) — push เข้า main กลายเป็น release อย่างไร และ script ของแต่ละ platform
- [Bump Rune](tooling/rune.md) — เปลี่ยน rev ของ Rune ให้ครบทุกที่ และเลือก rev ไหน
- [ขนาดของแอป](tooling/size.md) — ไฟล์ที่ส่งให้ผู้ใช้ประกอบจากอะไร ตัดอะไรออกที่ไหน อะไรยัง build ให้เร็ว และวัดอย่างไร
- [ความเร็ว](tooling/speed.md) — วัดกับเมล 50,000 ฉบับอย่างไร อะไรทำให้เร็ว และตัวเลขก่อนและหลัง
- [server จริงและรอบที่สุ่ม](tooling/real-servers.md) — Dovecot, Cyrus และ Postfix บนเครื่องนี้ และการสุ่มเหตุการณ์แล้วตรวจว่า Ore ตรงกับ server
