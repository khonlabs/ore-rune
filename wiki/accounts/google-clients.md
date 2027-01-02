---
sources:
  - crates/ore-seal/src
  - crates/ore-sync/src/google/client.rs
  - crates/ore-sync/src/google/grant.rs
  - apps/desktop/src/app/outside.rs
---

# client ที่ Google (`ore-seal`, `google::client`, `google::grant`, `app/outside`)

เกี่ยวข้อง: [เพิ่ม account และ sign in ใหม่](adding.md), [Sign in ผ่านเว็บ](web-sign-in.md), [รหัสผ่าน](passwords.md), [release](../tooling/release.md)

Gmail เข้าได้สามทาง เพราะไม่มีทางเดียวที่ใช้ได้กับทุกคน และ Ore ไม่มี client ของตัวเองที่ Google ให้คนทั่วไปใช้:

| ทาง | ใช้ได้กับ | ใช้ไม่ได้เมื่อ |
|---|---|---|
| App Password | Gmail ส่วนตัวที่เปิด 2-Step Verification | account ของที่ทำงานหรือสถานศึกษา และ Advanced Protection [ไม่มีให้สร้าง](https://support.google.com/accounts/answer/185833?hl=en); ไปไม่ถึงปฏิทิน |
| Google Sign‑In ด้วย client ของผู้ใช้เอง | account ที่สร้าง client ใน Google Cloud ได้ | ผู้ดูแล Workspace ไม่ให้ app นอกเข้าถึง Gmail |
| Google Sign‑In ด้วย client ของ founder (ลิงก์ Have an invite code?) | คนที่ founder ให้ Invite Code | เต็มโควตาผู้ใช้ของ client หรือผู้ดูแล Workspace ไม่ให้ |

`gmail.modify` เป็น restricted scope: client ที่ให้คนทั่วไปใช้ต้องผ่าน verification และ
[security assessment ทุกปี](https://developers.google.com/identity/protocols/oauth2/production-readiness/restricted-scope-verification).
ที่ยังไม่ผ่านขึ้นหน้าเตือนและรับผู้ใช้ใหม่ได้ 100 คนตลอดอายุของ project, ที่ยังเป็น Testing รับ test user ได้ 100 คนและ refresh token หมดอายุใน 7 วัน
([Google](https://support.google.com/cloud/answer/15549945?hl=en))

## client ของผู้ใช้เอง

- **ไฟล์ JSON เป็นทางเดียวที่ Ore รับ client** — `google::read_client` อ่านเฉพาะ client ชนิด Desktop app (`installed`) และบอกเป็นประโยคว่าไฟล์ที่เลือกคืออะไรแทน: client ของ web,
  key ของ service account, ไฟล์ที่ไม่มี secret. endpoint ใช้ของ Ore เสมอ ไม่ใช่ที่ไฟล์บอก: ไฟล์ที่แต่งขึ้นจึงส่งการ sign in ไปที่อื่นไม่ได้
- **Google ให้ดาวน์โหลด JSON ตอนสร้างเท่านั้น** และลบ client ที่ไม่ถูกใช้ 6 เดือน ([Google](https://support.google.com/cloud/answer/15549257?hl=en));
  client ที่หายหรือ secret ที่เปลี่ยน → `ClientGone` ([Sign in ผ่านเว็บ](web-sign-in.md)) → Reconnect… แล้วเลือกไฟล์ใหม่
- **ลิงก์ Open Google Cloud ไปที่ [personal use](https://support.google.com/cloud/answer/15544987?hl=en)** — client ที่คนสร้างใช้ได้คนเดียว: ไม่ต้อง verify, ไม่มีหน้าเตือน,
  ไม่มีโควตา 100 คน และ token ไม่หมดอายุใน 7 วัน. ต้องสร้างด้วย account เดียวกับที่จะเพิ่ม. ลิงก์ขอให้เปิด API ให้ด้วย แต่ยังไม่ได้ลองกับหน้าจริงของ Google ซึ่งต้อง sign in
- **API ที่ยังปิด รู้ก่อนเก็บอะไร** — หลัง sign in ถาม Gmail หนึ่งครั้ง (`gmail::shut_out`): API ปิด → บอกบน sheet พร้อมลิงก์เปิดใน project ของ client (เลข project คือส่วนหน้าของ
  client id), ผู้ดูแลไม่ให้ → บอก client id ที่ผู้ดูแลต้องอนุญาต; Gmail ตอบไม่ได้ชั่วคราว → เพิ่มตามปกติ

## client ของ founder

Ore ไม่มี server จึงไม่มีใครตรวจ code ให้: สิ่งที่แอปมีติดตัว ใครที่มีแอปก็อ่านได้ ทั้ง client, secret และเงื่อนไข `if code == …`. client ของ founder จึงอยู่ในแอปแบบที่ปิดผนึกด้วย code
(`Sealed`: PBKDF2 จาก code เป็น key ของ AES-256-GCM) และ **code ไม่อยู่ที่ไหนเลย**: ไม่อยู่ในโค้ด ในแอป หรือใน repo ซึ่งเป็น public; ใส่ผิดคือเปิดไม่ออก ไม่ใช่เทียบแล้วไม่ตรง

- ที่มันกันได้: คนที่ไม่มี code ใช้ client ไม่ได้ และเอาออกจากแอปไม่ได้ ตราบที่ code เดาไม่ได้ (คนที่มีแอปลองเดาได้ไม่จำกัดครั้ง)
- ที่มันกันไม่ได้: คนที่ได้ code ไปแล้วได้ client ไปด้วย และส่งต่อได้. ถอนรายคนไม่ได้; ถอนทุกคน = เปลี่ยน secret หรือลบ client ที่ Google (account ที่ใช้อยู่ได้ Reconnect…)
  แล้วออก release ด้วย client และ code ใหม่
- โควตาและหน้าเตือนข้างบนเป็นของ client ตัวนี้ ทุกคนที่ใช้ code นับรวมกัน
- `ORE_FOUNDER_CLIENT` = ผลของ example `seal` ตอนเริ่ม หรือตอน build ([release](../tooling/release.md)); ไม่มีหรืออ่านไม่ออก → ไม่มีลิงก์ Have an invite code?

## เก็บ client ไว้กับ account

- refresh token แลกได้เฉพาะโดย client ที่ได้มันมา (RFC 6749 §6) และแต่ละ account อาจใช้คนละ client: ใน keychain จึงเป็น JSON ของ client id, secret และ refresh token ด้วยกัน
  (`google::keep`). `GoogleGrant` (`Keep`) อ่านทั้งชุดทุกครั้งที่แลก และ `replace` แทนเฉพาะเมื่อทั้ง client และ token ยังเป็นตัวเดิม
- **token ที่เก็บไว้ก่อนหน้านี้ไม่มี client** → เท่ากับไม่มีอะไรเก็บไว้ (`NoCredentials`): account ขึ้น Reconnect… ครั้งเดียว แล้วผู้ใช้ให้ client ของตัวเองหรือ code. เมลที่มีอยู่ในเครื่องไม่หาย
- เลิกให้สิทธิ์ (`google::revoke`) ใช้แค่ token จึงทำได้ทั้งของเก่าและใหม่ และไม่ต้องมี client ใดติดมากับแอป
