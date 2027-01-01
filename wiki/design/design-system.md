---
sources:
  - crates/ore-ui/src
  - apps/desktop/src/shell/motion_tests.rs
---

# Design system (`ore-ui`)

- **8pt grid** — ระยะทุกค่ามาจาก `ore_ui::space` (`XS`=4 half-step, `SM`=8, `MD`=16, `LG`=24, `XL`=32); test ตรวจว่าทุก token อยู่บน grid
- **ภาษาออกแบบ** — มืดเป็นหลัก เงียบและโปร่ง: หน้าต่างทึบเกือบดำ (หรือเทาอ่อน) `bg_deep` → pane ที่สว่างขึ้นขั้นหนึ่ง `bg_base` → การ์ด → ช่องที่
  pane นั้นมีไว้เพื่อมัน (`raised`); แบบ Joined (`PaneStyle`) ทั้งหน้าต่างเป็น `bg_base` ผิวเดียว sidebar แถบบน และ pane คั่นกันด้วยเส้นบาง ชั้นน้อยลงหนึ่งขั้น; ความลึกมาจากขั้นของความสว่างและเส้นบาง 1 pt (เงาเดียวที่มีคือ `surface::lift`: y 1, blur 2 ใต้สิ่งที่ลอย);
  สีมาจาก "คน" (face) และ signal เท่านั้น ที่เหลือเป็นเทากลางล้วน; control เป็นสี่เหลี่ยมมุมมน (ไม่ใช่ capsule) ตาม `RADIUS`, มุมทุกผิวเป็น
  continuous corner และซ้อนกันแบบ concentric (รัศมีลูก = รัศมีแม่ − ระยะห่าง); state ทุกแบบเบา: hover = ink 5 %, press = ink 8 %,
  focus = เส้นบางสี `MUTED` (`PaletteFocus::Custom`) ไม่ใช่สีน้ำเงิน ทั้ง control ของ kit และสิ่งที่ Ore วาดเอง (`Cx::focus_ring` ใน `shell::view`); กระจก (glass) ใช้กับ control ที่ลอยเท่านั้น สิ่งที่อ่านไม่เคยวางบนกระจก; **ไม่มี gradient**: ทุกผิวและทุก control
  เป็นสีเรียบสีเดียว (`theme::flat`: ปุ่มทึบ, switch และ radio ไม่มีเงาสะท้อน); ปุ่มทึบ (`Submit`) มีหนึ่งเดียวต่อ pane หรือ dialog
  นอกจาก New Message ของแถบบน
- **พื้นหน้าต่างและ shell** — `SplitView` ใช้ `bg_deep` เป็นพื้นทึบของหน้าต่าง (ทึบโดยตั้งใจ: หน้าต่างโปร่งทำให้ Rune ไม่ให้ present lease
  นอก UI thread ซึ่ง scroll และ hover ต้องใช้ — ความโปร่งและ blur จึงมีแต่ใน popup และ `glass` ที่ลอย); แถบแท็บใช้ `Scheme::tabs`
  (แท็บใต้ pointer เป็นสีทึบที่ wash ทำบนหน้าต่าง, แท็บที่เปิดเป็นผิวยก: `layer_01` ในมืด, `bg_base` ในสว่าง + เส้นขอบ `hairline` ผ่าน
  `TabItem::decorate`) เพราะ `TabStrip` ทาปลายแท็บทับตัวเอง; sidebar ที่ลอยทับ pane (หน้าต่างแคบ หรือที่พับไว้แล้วชี้ขอบหน้าต่าง) สว่างกว่า pane
  หนึ่งขั้น + เส้นขอบ `border_base` + เงา `lift` (`Scheme::shell`) ให้เห็นว่าอยู่คนละชั้น; ที่ dock ไว้ไม่มีพื้นของตัวเอง จึงเป็นพื้นหน้าต่าง.
  แถบบนเป็นของเนื้อหา ไม่ใช่ของทั้งหน้าต่าง (`toolbar_in_panel`): sidebar สูงเต็มหน้าต่างข้างทั้งแถบและ pane เส้นแนวตั้งของมันจึงลากถึงขอบบน
  ส่วนเส้นใต้แถบเป็นขอบบนของ `stage` (สีขอบของ `Scheme::shell`: ไม่มีเมื่อแยก, `hairline` เมื่อ Joined) เริ่มที่ขอบ sidebar
- **สี (ink + signal)** — `Theme::new(accent)` สร้าง `Kit` จาก `PaletteSeed` ของทุก scheme ครั้งเดียว (light: หน้าต่าง #EBEBEB,
  page #FFFFFF, การ์ด #F5F5F5, ink #141414 · dark: หน้าต่าง #0E0E0E, page #161616, การ์ด #1F1F1F, ink #EDEDED); ink ที่เงียบกว่ามีสองขั้น
  `MUTED` (#525252 / #AEAEAE) และ `FAINT` (#666666 / #939393) ซึ่งยังได้ 4.5:1 บนทุกผิว รวมแถวที่เลือก (เทาที่เข้มกว่านี้ เช่น #7A7A7A
  ไม่ถึง 4.5:1 บนแถวที่เลือก); เส้นขอบ `border_muted` ink 8 % (`hairline`) และ `border_base` ink 12 % (`theme::settle`); `Theme::ore()` = `Theme::new(Accent::Ore)`
  - **`Pages`** — `Scheme::pages` คือ Kit สว่างและ Kit มืดที่เมลวาดบนตามสีที่หน้าออกแบบไว้ ไม่ว่า appearance ไหน (ทั้งสองแบบมีใน
    ทุก `Scheme` และตาม contrast ของมัน)
  - **`tints`** — `Scheme::tints`: 8 สี OKLCH (`Tint { fill, ink }`: สีเรียบของวงกลม + สีตัวอักษรบนมัน) สำหรับ face และชนิดไฟล์ เท่านั้น;
    `Scheme::tint_of(name)` เลือกจากชื่อ (FNV-1a ของชื่อที่ trim และเป็น ASCII ตัวเล็ก) คนเดิมจึงได้สีเดิม
    ทุกที่ทุกครั้ง — `ore-ui` ไม่รู้ว่าชื่อนั้นคือ email; `Scheme::tint_of_kind(extension)` ให้ชนิดไฟล์ที่คนจำเป็นสีได้สีนั้น (PDF แดง, ตาราง
    เขียว, เอกสารฟ้า, สไลด์อำพัน, รูปม่วง, zip คราม, เสียงและวิดีโอชมพู) นามสกุลอื่นได้สีแบบเดียวกับชื่อ
  - **รูปทรง** — `RADIUS` xs 6 (badge, ปุ่มไอคอน) · sm 10 (ปุ่ม, แท็บ, segmented, แถว, `cluster`) · md 12 (การ์ด, ช่องกรอก, `raised`) ·
    lg 20 (pane) · xl 28 (dialog): การ์ดใน pane ห่าง 8, ใน dialog ห่าง 16 จึงร่วมศูนย์กลางมุมกันพอดี; `theme::shapes` ตั้ง metrics ของ rune-kit
    (ไม่มีอะไรมนเกินครึ่งความสูง); popup เป็นกระจกฝ้า (blur 24, สีของมัน 88 %); `theme::soften` ให้ทุก elevation ของ kit เหลือขอบ + `lift`
  - **signal** ใช้เฉพาะ unread (วงแหวนรอบ face ที่มีของรอ), flag และ "ตอนนี้" ของปฏิทิน (เส้นเวลาปัจจุบัน, วงกลมของวันนี้ในหัววัน mini month และ Year,
    ชื่อเดือนนี้ใน Year) เท่านั้น: control ที่เปิดอยู่ (switch, เครื่องหมายถูก) เป็นหมึก (`Accent::fills` → `bg_accent` ของ kit, สิ่งที่อยู่บนมันคือ
    `knob_on`) เว้นแต่ผู้ใช้เลือก accent ของเครื่องเอง ซึ่งใช้กับทั้งสองอย่างเหมือนแอปอื่น; switch ที่ปิดในธีมมืดมี
    knob สีเทา `MUTED` ไม่ใช่ขาว เพราะหมึกของธีมมืดสว่างเท่าขาว สิ่งที่สว่างในหน้าจึงเป็นสิ่งที่เปิดอยู่เท่านั้น; ตัวอักษรบน signal
    เป็นสีขาว (`alternateSelectedControlTextColor` ของต้นฉบับ) จึงอ่านได้บน accent ทุกสี
  - **`Accent`** — `Ore`: ember (#E8501C / #FF6B3D) ของ Ore เอง | `Chosen(SystemAccent)`: accent ที่ผู้ใช้เลือกใน
    System Settings › Appearance แทน ember ทั้งสอง appearance เหมือนที่ AppKit ทำกับต้นฉบับ (หมึก และหน้าคงเดิม).
    `app/accent`: Rune ให้สีปัจจุบันของ accent (`rune::system_accent()`, อัปเดตและวาดหน้าต่างใหม่เองเมื่อผู้ใช้เปลี่ยน) แต่แยก
    Multicolor ออกจากสีน้ำเงินที่เลือกไม่ได้ (ทั้งคู่รายงานน้ำเงินของ macOS) Ore จึงถาม defaults ว่ามี `AppleAccentColor` ไหม
    (`AccentSetting::chosen`; ไม่มี = Multicolor ซึ่งให้แต่ละแอปใช้สีของตัวเอง) บน worker "ore-accent" — ตอน `App` เริ่มก่อน
    หน้าต่างแสดง (คำตอบมาก่อน frame แรก) และทุกครั้งที่ Ore กลับมาหน้าสุด (`App::focus`) เพราะการเลือกเกิดในแอปอื่น;
    `poll` → `App::take_accent` สร้าง `Theme` ใหม่เฉพาะเมื่อ `Accent` เปลี่ยน (สีที่ระบบเปลี่ยนก็ผ่านทางนี้). Windows และ Linux
    คง ember: Windows มี accent เสมอ ไม่เคยปล่อยให้แต่ละแอปเลือก, Rune บน Linux ไม่รายงาน accent; `Outside::memory`
    (demo, scene, test) ก็คง ember. scene `reading-accent` / `calendar-week-accent` ใช้ `AlwaysChosen` (ไม่มีหน้าต่างจริง
    จึงเป็นน้ำเงินของ macOS); test ใน `theme/tests.rs` และ `app/accent/tests.rs`
- **ตัวอักษร** — ใช้ `k.ty.*` ของ rune-kit (`ui` 13/20, `ui_medium`, `small` 11/16, `body` 14, `body_medium`); `ui_compact` ของ Ore
  เป็น 14/18 (ช่องกรอก, sidebar, เมนู, แท็บ: `theme::words`); ขนาดใหญ่มีอย่างเดียวคือ
  `ore_ui::display::title` 16 (หัวเรื่องของ conversation): medium (`display::MEDIUM` 500) ไม่ใช่ตัวหนา บีบช่องไฟเล็กน้อย และโตตามขนาดที่ผู้ใช้อ่าน;
  test ใน `display/tests.rs`
- **surface** — `ore_ui::surface`: `pane(k, content)` (pane หนึ่งในหลายอันบนหน้าต่าง: `bg_base` + เส้นบาง `hairline` + `clip_soft(0.0)`),
  `card` (ผิวของตัวเองบน pane: `layer_01` + `hairline`), `raised` (ช่องเดียวที่หน้านั้นมีไว้เพื่อมัน เช่นช่องถามของผู้ช่วย: สว่างกว่า card),
  `tile` (การ์ดไม่มีขอบ หนึ่งในหลายอันที่เหมือนกัน), `glass(k, content, height, radius)`
  (กระจก: blur ฉากหลังใต้สีของมัน 92 % จึงอ่านออกแม้ลอยทับรูปสีขาว + ขอบ `border_base` + `lift` — แถบที่ลอย; `radius` ร่วมศูนย์กลางกับปุ่มบนมัน),
  `cluster` (กลุ่มปุ่มบนผิวทึบอันเดียว สูง `CLUSTER` 32 มุม `cluster_radius`), `lift(dark)` (เงาเดียวของสิ่งที่ลอย), `LINE` (เส้น 1 pt); test ใน `surface/tests.rs`
- **พื้นของหน้า** — `Scheme::page` คือสีที่อยู่ใต้หน้าใน pane ซึ่งไม่ใช่ `bg_base` เสมอ: pane เดียวแบบ Separate ไม่มีกรอบ หน้าของมันจึงอยู่บนสีของ
  หน้าต่าง (`workspace::frame` บอกผ่าน `Scheme::on_window`). สิ่งที่ค้างบนหน้าให้ที่เหลือเลื่อนลอดใต้ทาสีนี้ ไม่อย่างนั้นเห็นเป็นแถบคนละสี
- **face** — `ore_ui::face`: `Face::new(initials).tint(..).logo(..).size(..).ringed(..).build(scheme)` — วงกลมขนาด `SMALL` 24 /
  `SIZE` 40 / `LARGE` 56: logo บน `logo_ground` หรือ initials บนสีเรียบของ `Tint`; `ringed` วาดวงแหวนสี `signal` รอบนอกโดยไม่กินที่
  (face ที่มีวงแหวนอยู่ตำแหน่งเดียวกับที่ไม่มี); `stack(faces, size, ground)` ซ้อน face เป็นกลุ่ม คั่นด้วยขอบสีพื้น; ซ่อนจาก assistive
  technology (ชื่ออยู่ข้าง ๆ); test ใน `face/tests.rs`
- **prose** — `ore_ui::prose` สำหรับเนื้อหาที่อ่านยาว (เนื้อหาเมล): ระยะระหว่าง block/รายการ, หัวข้อ 3 ระดับ, pre;
  ทุก style รับ `TextScale` — ขั้นคงที่ 80, 90, 100, 110, 125, 150, 175, 200 % (`bigger`/`smaller` เป็น `None` ที่ปลาย)
  ขยายเฉพาะขนาดตัวอักษรและความสูงบรรทัด (ปัดเป็น point เต็ม); ระยะระหว่าง block ยังอยู่บน grid และรูปคงขนาด
- **ไอคอน** — `ore_ui::icons` เป็น SVG 16pt `currentColor`
- **motion** — `ore_ui::motion`: สิ่งที่ทำซ้ำวันละหลายร้อยครั้งอยู่นิ่ง (การเลือก, scroll, พิมพ์) ยกเว้นเนื้อหาที่ก้าวไปหาตัวข้าง ๆ:
  `step_in(Some(edge))` เข้ามาจาก `edge` หนึ่งก้าว (`STEP` = `space::XL` ไม่ใช่ทั้งกรอบ จึงอ่านเป็นหน้าที่เลื่อนต่อ ไม่ใช่หน้าอื่น
  ทับ) พร้อมจางเข้า, `step_in(None)` แสดงที่ของมันทันที; `stepping(frame)` ให้สิ่งที่ออกหายทันทีและสิ่งที่เข้าขยับในกรอบ
  (`clip_soft(0.0)`); Reduce Motion ให้ Rune เล่นแค่การจาง. ใช้กับ reader (เมลถัดไปใน list); test ใน `motion/tests.rs`
  ยึด offset, การหายทันที และการจางอย่างเดียวภายใต้ Reduce Motion
- **ตรวจการเคลื่อนไหว** — `shell/motion_tests.rs` เล่นสิ่งที่ผู้ใช้ทำในหน้าต่างทั้งบาน (เพิ่ม ปิด ย่อ เรียกคืน ลาก pane, แท็บใหม่, เมลถัดไป,
  sidebar) ที่ 120 Hz ผ่าน `rune::motion_gate` ซึ่งหาสิ่งที่กระโดด ซ้อนกัน กระตุก หรือไม่หยุด; ข้อยกเว้นอยู่ใน `ALLOW` พร้อมเหตุผล
  และข้อที่ไม่มีอะไรใช้แล้วทำให้ test ตก. งานที่ขอจาก thread อื่นเข้าครบก่อนเฟรมถัดไปโดยนาฬิกาไม่เดิน (`Played::take_in`)
  และเฟรมที่คำตอบมาถึงต้องเหมือนเฟรมถัดมา ไม่มีอะไรโผล่แค่เฟรมเดียว;
  ผลจึงเหมือนเดิมไม่ว่าเครื่องจะยุ่งแค่ไหน. `MOTION_GATE=<ชื่อ cell>` เล่นเฉพาะ cell นั้น, `MOTION_GATE_OUT=<file>` เขียนรายงาน
- **panes** — `ore_ui::panes::Panes` ดูหน้าต่าง: แท็บและ pane; test ใน `panes/tests.rs` ยึดการแบ่งความกว้าง การลากช่องว่าง การลากสลับที่
  และทางเข้าออกของ pane
- **contrast** — `Theme` สร้างทุก `Scheme` ครั้งเดียวตอน launch: สอง appearance × สอง `Contrast` (`Standard`, `Increased`);
  shell เลือกด้วย `Contrast::of(cx)` (Increase Contrast ของ Mac, contrast theme ของ Windows, portal `contrast` ของ Linux) —
  scheme แบบ `Increased` ใช้ `Kit::increased_contrast` (คำและไอคอนที่จางเข้าใกล้หมึก, เส้นขอบเข้มขึ้น; หมึก หน้า และ signal
  คงเดิม) และบอก `contrast` ไว้ให้ view ที่จางหรือตีเส้นตามกฎของตัวเอง: event ในปฏิทินไม่จาง (จบแล้ว, ปฏิเสธ) และมีเส้นรอบทุกอัน
  (`Look::steps_back`, `Look::paint`)
- **popover** — `Scheme::new` เปิด `kit.popover_escape`: Escape ปิด popover (เช่น Outbox) แบบเดียวกับ menu และ dialog
- **อะไรอยู่บนอะไร** — ทุกอย่างที่ลอยเหนือหน้าต่างอยู่ใน `layer` อันเดียว อันที่วางทีหลังอยู่บน. ลำดับที่ `shell/view.rs` เรียก `overlays` จึงคือลำดับบนจอ:
  คำถามต้องวางหลังรายการที่มันถามถึง
- **format** — `ore_ui::format`: วันที่ในรายการ/header, `time_of_day` ("14:05"), ขนาดไฟล์, จำนวนพร้อมคำนับ (`counted`: "1 message",
  "3 messages"); อ่านนาฬิกาด้วย `now()` และ zone ด้วย `zone()`
  (ระบบตอบครั้งหนึ่งแล้วจำไว้หลายนาที; `reread_zone()` ให้ครั้งถัดไปถามใหม่ — `App::focus` เมื่อหน้าต่างกลับมา และการสลับมา
  ครึ่งปฏิทิน เรียกมัน)
  - `short_date` (แถวใน list) นับเป็นวันบนปฏิทินใน zone ของผู้ใช้ ไม่ใช่ช่วง 24 ชั่วโมง: วันนี้ → เวลา ("09:41"), เมื่อวาน →
    "Yesterday", 2–6 วันก่อน → วันในสัปดาห์แบบสั้น ("Fri"), ก่อนนั้นในปีนี้ → "3 Dec", ปีก่อน → "3 Dec 2025"; เวลาในอนาคต
    (นาฬิกาตั้งผิด) แสดงวันที่
  - `day_end` คือเที่ยงคืนถัดไปใน zone: list จำไว้ (`dates_until`) — `refresh` คืน true เมื่อวันที่นับจากเปลี่ยน (เที่ยงคืน, ตั้ง
    นาฬิกา, ย้าย zone) และ `dates_due` บอก app ให้ปลุกหน้าต่างตอนนั้น แถวจึงไม่ค้าง "09:41" ของเมื่อวาน
- **suggestions** — `ore_ui::suggestions`: สิ่งที่ช่องพิมพ์แนะนำในรายการที่ห้อยจากช่อง (To/Cc/Bcc, แขกของ event, `@` ของ assistant).
  `Suggestions` ไม่เคยว่าง (ไม่มีอะไรแนะนำ = `None`) และมีหนึ่งอันที่ถูกเลือกไว้เสมอ. คีย์บอร์ดอยู่ในช่องตลอด ช่องจึงถาม `ListKey::of` ก่อนว่าปุ่มเป็นของ
  รายการไหม: ↓/↑ เลื่อน, Return เลือก, Escape ปิดจนกว่าจะพิมพ์อีก, Tab แล้วแต่ช่อง (composer เลือก, แขกของ event และ assistant ปิดแล้วไปต่อ);
  ระหว่างที่ input method ประกอบคำอยู่ ทุกปุ่มเป็นของช่อง
- **widgets** — `ore_ui::widgets`: `selectable` (ข้อความที่ลากเลือกและ copy ได้ แถบคลุมเป็น `Kit::selection` ของ Kit ที่วาดมัน —
  แถบของ Rune เองเป็นขาว 20% ซึ่งมองไม่เห็นบนหน้าสว่าง; ทางเดียวที่ทำให้ข้อความเลือกได้ `El::selectable` ตรง ๆ clippy ไม่ให้),
  `writing_area` (ช่องหลายบรรทัดที่ใช้เขียน: ข้อความ, signature, แนวการเขียน, notes ของ event — Return ขึ้นบรรทัดใหม่. `TextArea` ของ Rune
  เริ่มมาแบบช่องแชตซึ่ง Return คือส่ง ช่องที่ไม่มีอะไรให้ส่งจึงกด Return แล้วเงียบ; `TextArea::new` ตรง ๆ clippy ไม่ให้ เว้นช่องของ
  [แชตกับผู้ช่วย](../app/assistant-chat.md) ซึ่ง Return ถาม และ ⇧Return ขึ้นบรรทัดใหม่),
  empty state, unread dot, avatar (initials บนวงกลม `layer_02`, ซ่อนจาก assistive technology เพราะชื่ออยู่ข้าง ๆ),
  `glyph_tile` (glyph สี accent บน tile `layer_02` มุมโค้ง 2/9 ของด้าน: mark ของ welcome และหัวของ sheet account — ซ่อนจาก
  assistive technology เพราะคำอยู่ข้าง ๆ), `letter_tile` (tile เดียวกันที่มีตัวอักษรไม่เกินสามตัวแทน glyph: ผู้ให้บริการเมลที่ไม่มี glyph ของตัวเอง), `file_tile` (ชนิดของไฟล์: นามสกุลไม่เกินสี่ตัวบนสีของมัน หรือ glyph ไฟล์ — ตัวอักษร
  และมุมเป็นสัดส่วนของด้าน จึงใช้ได้ทุกขนาด),
  `chip` (ป้ายเล็กปลายมนสูง `CHIP` 24: glyph + คำ), `marked_text` (คำที่ค้นเจอเป็นตัวหนา) และ `dialog_body` (เนื้อหาใน rune-kit `Dialog` เยื้องเท่า title/ปุ่ม
  ตาม `DialogMetrics::padding` เพราะ Dialog pad แค่ header กับ footer; `dialog_inset` คือระยะนั้น; `dialog_text` เมื่อเนื้อหา
  เป็นคำล้วน: ตัดขึ้นบรรทัดใหม่ในความกว้างของ dialog; `dialog_title` เมื่อชื่อมีคำที่คนอื่นตั้ง: title ของ Dialog ตัดบรรทัดแค่ระหว่างคำ
  ที่อยู่ยาวจึงล้นออกนอก dialog ถ้าไม่ผ่านมัน), `Confirm` (คำถามก่อนทำสิ่งที่เอาคืนไม่ได้หรือที่ควรคิดก่อน: ปุ่มที่ทำกับปุ่มที่คงไว้
  อย่างเดิม ซึ่งเป็นค่าเริ่มต้นเสมอ — Return กดมัน, Space ก็เช่นกันเพราะมันถือ focus, และ Escape ปิดแบบเดียวกัน; `LinkCheckDialog`
  คือคำถามนั้นของลิงก์ที่อาจหลอก), `note` กับ `loader` (คำและ loader ที่ท้ายรายการบอกว่ายังมีอะไรจะมา),
  `working` (loader กับคำว่ากำลังทำอะไร ในที่ของสิ่งที่งานนั้นจะให้) และ `ellipsis_toggle`
  (จุดสามจุด `icons::ELLIPSIS` บน pill เงียบ ๆ แบบ "Show trimmed content" ของ Gmail: rune-kit `Button` GhostMuted ขนาด Mini บนพื้น
  `layer_02` รัศมีเดียวกับปุ่ม — hover/press ของปุ่มทาทับพื้นนั้น, `expanded` ค้างพื้นตอนกดตอนแสดงอยู่; ชื่อ "Show {name}"/"Hide {name}")
  `quiet_button` (`IconButton` GhostMuted ที่มีแค่ glyph: คำเดียวเป็นทั้ง tooltip และชื่อ เพราะ `label` กับ `help` ที่เหมือนกัน
  screen reader อ่านสองรอบ; ใส่ `label` ต่างหากเมื่อ tooltip อธิบายมากกว่าบอกชื่อ), `coming_button` (ปุ่มนั้นที่ `Loader`
  แทน glyph ทันทีขณะสิ่งที่กดขอกำลังมา) และ `working_button` (ปุ่มนั้นที่งานยังทำต่อหลังกด เช่น Get Mail: glyph ค้างที่เดิมจนงานนานถึง
  `CHECK_SHOWS_AFTER` (1 s, กฎเดียวกับเครื่องหมายใน sidebar) แล้ว `Loader` เข้าแทน; `work_slot` คือกฎนั้นสำหรับสองอย่างใดก็ได้ที่ผลัดที่กัน และ
  `working_glyph` สำหรับ glyph ในปุ่มของตัวเอง, สิ่งที่คนรออยู่ตรงนั้นใช้ `WORK_SHOWS_AFTER` (0.5 s) — loader `enter_delay` และ glyph ออกด้วย
  `child_exit_motion` ที่หน่วงเท่ากัน; งานที่จบเร็วกว่านั้นไม่มีอะไรกระพริบ เพราะ glyph ที่กลับมาระหว่างออกกลับทันที และ loader
  ที่ยังรอหายไปโดยไม่มีใครเห็น)
- **keys** — `ore_ui::keys`: ตารางคีย์ของ feature และคีย์ที่ผู้ใช้ตั้งทับ ([คีย์ลัด](../app/shortcuts.md)) — ไม่รู้เรื่องเมล ชื่อ action มาจาก feature
