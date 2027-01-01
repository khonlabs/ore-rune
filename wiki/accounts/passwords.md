---
sources:
  - crates/ore-keychain/src
  - apps/desktop/src/app/keys.rs
---

# รหัสผ่าน (`ore-keychain`, `app/keys`)

รหัสผ่านของ account (app-specific password ของ iCloud, รหัสผ่าน IMAP, refresh token ของ account ที่ sign in บนหน้าของ
service ซึ่งของ Google อยู่กับ [client ที่ได้มันมา](google-clients.md)) อยู่ในที่เก็บของระบบเท่านั้น
ไม่เคยลงไฟล์ของ Ore: keychain ของ login (macOS), Credential Manager (Windows), Secret Service (Linux: GNOME Keyring,
KWallet) ผ่าน keyring-core กับ store ของแต่ละ platform

- **`Keychain`** — `read(account) -> Option<Secret>`, `write` (แทนของเดิม แล้วอ่านกลับให้แน่ว่าเก็บไว้จริง: store ที่รับแล้วทำหาย
  fail ตอนนี้ ไม่ใช่ตอน sign in ครั้งถัดไป), `delete` (ไม่มีอยู่ = ลืมแล้ว), `replace(account, old, new)` (แทนเฉพาะเมื่อ
  ที่เก็บอยู่ยังเป็น `old` เป็นขั้นเดียวกับการเปลี่ยนอื่นที่ผ่าน keychain ตัวนั้น → `false` ถ้ามีตัวอื่นมาแทนหรือถูกลืมไปแล้ว:
  ไม่เขียนทับ ไม่เขียนคืน). ทุก call อาจนาน (ระบบถามผู้ใช้ให้ปลดล็อก) →
  เรียกบน worker เท่านั้น
- **`SystemKeychain::new(service)`** — generic password ชื่อ service ของ Ore (`com.khonlabs.ore.accounts`) ต่อ account (ชื่อ
  = id ของ account); ไม่แตะระบบจนถูกขอครั้งแรก, ไปไม่ถึง (Linux ที่ไม่มี Secret Service) → `Unavailable` แล้วลองใหม่ครั้งถัดไป
  (Secret Service อาจเริ่มหลัง Ore); หลายอันที่ชื่อเดียวกัน (โปรแกรมอื่นเขียนด้วย) ถูกลบให้อันใหม่. `Error` เป็นประโยค
  (`Unavailable` / `Locked` / `Failed`) ที่ไม่เคยมีรหัสผ่านอยู่ข้างใน; ทุก call ถือ lock `using` ตลอดการอ่านหรือการ
  เปลี่ยน — refresh token ที่ Microsoft ให้ใหม่ระหว่างที่ account ถูกลบ (sync worker แลกค้างอยู่ตอน `Keys` ลืม) จึงไม่ถูกเขียน
  กลับเป็น secret ที่ไม่มี account และไม่อยู่ในรายการให้ sweep และตัวที่ได้ระหว่างที่ผู้ใช้ sign in ใหม่ไม่ทับของที่ผู้ใช้เพิ่งให้
- **secret ที่ยาวเกินที่เก็บ** — Credential Manager รับ entry ละไม่เกิน
  [2560 byte](https://learn.microsoft.com/en-us/windows/win32/api/wincred/ns-wincred-credentialw) ซึ่งเป็น 1280 ตัวอักษร (UTF-16)
  ส่วน refresh token ของ Microsoft [ไม่มีความยาวสูงสุดที่บอกไว้](https://learn.microsoft.com/en-us/answers/questions/1657854/oauth-2-0-refresh-token-and-access-token-max-lengt)
  และของที่ทำงานยาวกว่านั้นได้. store ที่บอกว่ายาวไป → `Pieces`: secret อยู่ใน entry ย่อย `<ชื่อ>.a0`, `.a1` … ชิ้นละ 600 ตัวอักษร และ
  entry ของมันเองบอกว่ามีกี่ชิ้นอยู่ฝั่งไหน; ตัวที่มาแทนเขียนลงอีกฝั่ง (`b`) แล้วจึงเปลี่ยน entry หลักเป็นขั้นสุดท้าย — ปิดเครื่องหรือเขียนไม่สำเร็จ
  กลางทางจึงยังมีตัวเดิมครบ; ลืม secret ลบทั้งสองฝั่ง จากชิ้นสุดท้ายมาหาชิ้นแรก:
  ที่ลบไม่สำเร็จกลางทางจึงยังนับเจอจากชิ้นแรก และการลืมครั้งต่อไปลบต่อจนหมด
- **`MemoryKeychain`** — demo, scene และ test ไม่เคยแตะ keychain ของผู้ใช้ (`Outside::memory`)
- **`Secret`** (`ore-core`) — ข้อความที่ถูกเขียนทับเมื่อ drop (`zeroize`), debug print เป็น `Secret(…)`; อยู่ใน `ore-core`
  เพื่อให้รหัสที่พิมพ์ใน secure field เดินทางจาก form (feature) ถึง keychain เป็น `Secret` ตลอดทาง
- **`Credentials`** (`ore-sync`) — รหัสผ่านของ account อ่านจาก keychain ทุกครั้งที่ connection จะ sign in (เปลี่ยนในที่เก็บแล้ว
  connection ถัดไปใช้อันใหม่, ไม่ถือไว้ใน memory ระหว่าง connection) และอ่าน **ก่อน** ต่อ server: ไม่มีรหัส → `NoCredentials`
  โดยไม่แตะ network → sync ของ account เป็น `SignedOut` (กุญแจข้างชื่อ) และไม่มีเมลถูกส่งจนผู้ใช้ sign in;
  `Credentials::given(secret)` = รหัสที่ผู้ใช้เพิ่งกรอก ใช้ลอง sign in ก่อนเก็บ (`ore_sync::sign_in`)
- **secret ที่ต้องลืม** (`MailStore::secrets_to_forget`) — id ของ account ที่ที่เก็บของระบบอาจยังมี secret อยู่ทั้งที่ Ore
  ไม่มี account นั้นแล้ว; `remove_account` ใส่ id ลงรายการใน journal เดียวกับการลบ จึงลงไฟล์ใน transaction เดียวกัน (ตาราง
  `secret_to_forget`, V15) — ปิด Ore ก่อน worker ลืมทันก็ไม่มี secret ที่ไม่มีใครรู้ว่าต้องลืม; ออกจากรายการเมื่อ worker บอก
  ว่าลืมแล้ว (`secret_forgotten`) หรือ account ที่ id นั้นถูกเพิ่ม (`add_account`); `fresh_account_id` ไม่ให้ id ที่อยู่ในรายการ
- **app** — `Outside::own` ให้ `SystemKeychain` ตัวเดียวแก่ `Keys` และ `Providers` (`Outside::memory`: `MemoryKeychain`); ลบ account → `Keys::forget` บน
  worker `ore-keychain` ตามลำดับ, worker บอกผลเป็น `Said`: `Forgotten(id)` → `MailStore::secret_forgotten(id)`, ลืมไม่ได้ →
  `Failed` บอกผู้ใช้ ("The password for “…” is still kept: …. Ore tries again when it next opens."); เปิดไฟล์ (`Done::Loaded`) →
  `Keys::sweep(id)` ทุก id ในรายการ (เงียบเมื่อลืมไม่ได้: ยังอยู่ในรายการ ลองใหม่ครั้งหน้า); sign in ของ account ใหม่ใส่ id สุ่ม
  ลงรายการก่อนเก็บอะไร (ไม่ถูกรับ → sweep, ถูกรับ → `add_account` เอาออก) และรหัสที่ให้ใหม่กับ account ที่ถูกลบระหว่าง sign in
  ถูกใส่รายการแล้ว sweep; ปิด Ore รับ `Said` ที่เหลือก่อน save สุดท้าย; ลบและเลิกให้สิทธิ์ →
  `Keys::forget_and_revoke(id, name, revoker)`: worker อ่าน secret, ลืมมัน แล้วจึงให้ `Revoker` ใช้ secret ที่อ่านไว้ — ไม่มี secret
  หรือ service ไม่รับ → บอกผู้ใช้ (`unrevoked`: "Ore couldn’t end its access to “…”. The account is removed from this computer;
  remove Ore from that account’s security settings to end its access.") แต่ account และ secret ก็ไปแล้ว; copy ที่ไม่มีวิธีเลิก
  (`Servers::revoker` = `None`) ลืมและบอกทันที; ปิด Ore รอ (≤ 2 s) ให้ลืมที่ค้างอยู่. account ใหม่ได้ id สุ่มที่ไม่ซ้ำกับที่เคยมี รหัสผ่านที่ห้อยกับ id จึงไม่มีทางกลายเป็นของ account อื่น
