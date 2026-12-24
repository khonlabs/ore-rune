---
sources:
  - apps/desktop/src/hosts.rs
  - apps/desktop/src/shell/view.rs
  - features/sidebar/src/lib.rs
---

# Feature pattern

เกี่ยวข้อง: [หลักการและชั้น dependency](overview.md), [แท็บและ pane](../app/workspace.md)

feature ทุกตัวหน้าตาเดียวกัน (ย่อจาก `features/sidebar`):

```rust
pub trait SidebarHost: 'static {               // สิ่งที่ feature ต้องการจาก app — เท่านั้น
    fn store(&self) -> &MailStore;
    fn selected_scope(&self) -> Scope;
    fn select_scope(&mut self, scope: Scope);
    fn arrangement(&self) -> &Arrangement;    // state ของ feature เอง ที่ app ถือไว้ให้
    fn arrangement_mut(&mut self) -> &mut Arrangement;
    …
}

pub fn view<H: SidebarHost>(host: &H, scheme: &Scheme, footer: Option<El>) -> El   // generic เฉพาะที่ขอบ callback ของ El
```

- handler ใน view เป็น `move |host: &mut H, _| host.select_scope(scope)` — feature ไม่รู้ว่า `H` คือ `App`
- state ที่เป็นของ feature เอง (เมื่อมี) เป็น struct ของ feature (`Reader`, `Dock`, `MessageList`, …) ที่ `App` ถือเป็น field แล้ว host trait คืน `&` / `&mut` ของมัน
- host trait บอกสิ่งที่ feature *ต้องการ* ไม่ใช่สิ่งที่ app มี: `impl` ใน `hosts/` จึงเป็นบรรทัดเดียวที่ส่งต่อให้ `App` แทบทั้งหมด งานจริงอยู่ใน `app/`
- feature ไม่รู้จักกัน app เป็นคนประกอบ: `outbox::view` คืน El ที่ `shell/view.rs` ส่งให้ `sidebar::view` เป็น footer. สิ่งที่ลอยเหนือหน้าต่าง (เมนู, คำถาม, dialog)
  view ใส่ใน `layer` ที่รับมา หรือมีฟังก์ชัน `overlay(s)` ของมันเอง ซึ่ง `shell/view.rs` เรียกตามลำดับที่ซ้อนกัน
- **พฤติกรรมที่มี mode/phase** (drag, request/retry, compose/send, sync) ต้องเป็น state machine ชัด ๆ:
  `enum State` ที่แต่ละ variant ถือเฉพาะข้อมูลที่ valid + `fn step(&mut State, Event) -> Effects` ที่คืน effect
  ไม่ทำเอง (`rune::machine`) — ห้ามใช้ `bool`/`Option`/timestamp หลายตัวประกอบกันแทน mode

## เพิ่ม feature ใหม่

1. `features/<id>/` → crate ชื่อ `ore-feature-<id>`, `#![forbid(unsafe_code)]`, depend ได้แค่ `rune`, `rune-kit` และ crate ที่ [feature ใช้ได้](crates.md)
2. เพิ่มใน `members` และ `[workspace.dependencies]` ของ root `Cargo.toml`
3. ประกาศ `<Name>Host` trait + `view`
4. `apps/desktop/Cargo.toml` เพิ่ม dependency → `hosts.rs` หรือ `hosts/<id>.rs` เพิ่ม `impl <Name>Host for App` → ถ้าเป็น pane เพิ่ม
   `Shows` แล้ววาดใน `hosts/workspace.rs`, ไม่งั้นวางใน `shell/view.rs`
5. `scripts/arch-check.sh`
