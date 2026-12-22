---
sources:
  - Cargo.toml
  - rust-toolchain.toml
---

# Bump Rune

1. ดู `git show <rev>:Cargo.toml` ใน repo Rune → เทียบรายการ `[patch.crates-io]`
2. เปลี่ยน rev ทุกบรรทัดใน root `Cargo.toml` + toolchain ใน `rust-toolchain.toml` ให้ตรงกับ Rune
3. `cargo check` ต้องไม่มี `Patch ... was not used` → `scripts/arch-check.sh`
