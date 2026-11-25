> [!WARNING]
> **HISTORICAL / SUPERSEDED DOCUMENT**
> This report reflects an earlier development milestone and contains metrics or claims superseded by `docs/independent_verification/00_FINAL_VERDICT.md` and the canonical Omega specifications (`docs/00_OMEGA_VISION_AND_SCOPE.md` .. `docs/04_REVERSE_ROADMAP_AND_BACKLOG.md`).

# 02. Server Security Hardening
## DNS Rebinding Defense, CSRF / Cross-Site Mitigations & Constant-Time Validation

---

## 1. DNS Rebinding & Host Header Validation

### The Threat:
DNS rebinding allows an attacker who controls a domain name (e.g. `attacker.com`) to manipulate DNS TTL to point the domain to `127.0.0.1` after an initial browser load. If the local server accepts arbitrary `Host: attacker.com` headers, scripts running on `attacker.com` can send unauthorized requests to the local server, bypassing Same-Origin Policy.

### Remediation:
In `server_rust/src/util.rs` and `router.rs`:
```rust
pub fn is_allowed_host(host_header: &str) -> bool {
    let clean = host_header.split(':').next().unwrap_or("").trim().to_ascii_lowercase();
    matches!(
        clean.as_str(),
        "localhost" | "127.0.0.1" | "0.0.0.0" | "177.3.222.50" | "177-3-222-50.sslip.io"
    )
}
```
Any request presenting an unrecognized `Host` header is immediately rejected at the router entry point with HTTP 400 Bad Request before any routing or parsing takes place.

Verified by `util::tests::test_is_allowed_host` and `test_security.py`.

---

## 2. Cross-Origin (CORS) & Cross-Site (CSRF) Protection

### Mutating API Protections:
For all state-changing endpoints (`/api/rms/import`, `/api/play/*`):
1. **`Sec-Fetch-Site` Validation**:
   - Modern browsers automatically send the `Sec-Fetch-Site` header.
   - If `Sec-Fetch-Site == "cross-site"`, the server immediately rejects the request with HTTP 403 Forbidden.
2. **`Origin` Header Validation**:
   - If present, the `Origin` header is stripped of protocol and port, and the host is verified against the allowed host list.
   - Requests from unauthorized origins (e.g. `https://evil.com` or `http://localhost.evil.com`) are rejected with HTTP 403 Forbidden.

Verified by `util::tests::test_is_allowed_origin` and `test_security.py`.

---

## 3. Timing Side-Channel Mitigation

### The Threat:
Standard string equality (`a == b`) terminates comparison at the first mismatched byte. An attacker measuring microscopic HTTP response time differences can progressively infer secret session tokens byte-by-byte.

### Remediation:
In `server_rust/src/util.rs`:
```rust
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.bytes().zip(b.bytes()) {
        diff |= x ^ y;
    }
    diff == 0
}
```
All token validation in `is_valid_token()` executes in constant time regardless of where mismatches occur.

Verified by `util::tests::test_constant_time_eq`.
