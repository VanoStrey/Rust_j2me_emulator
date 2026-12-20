use std::collections::HashMap;

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct RecordStore {
    pub name: String,
    pub records: HashMap<i32, Vec<u8>>,
    pub next_id: i32,
    pub version: i32,
    pub last_modified: u64,
}

impl RecordStore {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            records: HashMap::new(),
            next_id: 1,
            version: 1,
            last_modified: 0,
        }
    }

    pub fn add_record(&mut self, data: &[u8]) -> i32 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        self.records.insert(id, data.to_vec());
        self.version = self.version.saturating_add(1);
        self.last_modified = self.last_modified.saturating_add(1);
        id
    }

    pub fn get_record(&self, id: i32) -> Option<&[u8]> {
        self.records.get(&id).map(|v| v.as_slice())
    }

    pub fn set_record(&mut self, id: i32, data: &[u8]) -> bool {
        if let Some(rec) = self.records.get_mut(&id) {
            *rec = data.to_vec();
            self.version = self.version.saturating_add(1);
            self.last_modified = self.last_modified.saturating_add(1);
            true
        } else {
            false
        }
    }

    pub fn delete_record(&mut self, id: i32) -> bool {
        if self.records.remove(&id).is_some() {
            self.version = self.version.saturating_add(1);
            self.last_modified = self.last_modified.saturating_add(1);
            true
        } else {
            false
        }
    }

    /// Record ids in ascending order, as an enumeration must yield them.
    pub fn ids(&self) -> Vec<i32> {
        let mut ids: Vec<i32> = self.records.keys().copied().collect();
        ids.sort_unstable();
        ids
    }

    pub fn get_num_records(&self) -> i32 {
        self.records.len() as i32
    }

    pub fn get_next_record_id(&self) -> i32 {
        self.next_id
    }

    pub fn get_size(&self) -> i32 {
        let mut total: i32 = 0;
        for r in self.records.values() {
            let chunk = r.len().min(i32::MAX as usize) as i32;
            total = total.saturating_add(chunk);
        }
        total
    }
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct RmsManager {
    pub stores: HashMap<String, RecordStore>,
}

impl RmsManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn open(&mut self, name: &str, create: bool) -> Result<&mut RecordStore, String> {
        if !self.stores.contains_key(name) {
            if create {
                self.stores.insert(name.to_string(), RecordStore::new(name));
            } else {
                return Err(format!("RecordStoreNotFound: {}", name));
            }
        }
        self.stores
            .get_mut(name)
            .ok_or_else(|| format!("RecordStoreNotFound: {}", name))
    }

    /// Names of currently open stores, for diagnostics.
    pub fn names(&self) -> Vec<String> {
        self.stores.keys().cloned().collect()
    }

    pub fn delete(&mut self, name: &str) -> bool {
        self.stores.remove(name).is_some()
    }

    pub fn list(&self) -> Vec<String> {
        self.stores.keys().cloned().collect()
    }

    /// Binary serialization of all stores for IndexedDB / localStorage
    pub fn serialize(&self) -> Vec<u8> {
        let mut buf = Vec::new();
        // Magic
        buf.extend_from_slice(b"RMS1");
        // Count of stores
        buf.extend_from_slice(&(self.stores.len() as u32).to_le_bytes());

        for (name, store) in &self.stores {
            let name_bytes = name.as_bytes();
            buf.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            buf.extend_from_slice(name_bytes);
            buf.extend_from_slice(&(store.next_id).to_le_bytes());
            buf.extend_from_slice(&(store.records.len() as u32).to_le_bytes());

            for (&id, data) in &store.records {
                buf.extend_from_slice(&id.to_le_bytes());
                buf.extend_from_slice(&(data.len() as u32).to_le_bytes());
                buf.extend_from_slice(data);
            }
        }
        buf
    }

    /// Binary deserialization with strict bounds checking (rejects truncated or malformed streams)
    pub fn deserialize(&mut self, bytes: &[u8]) -> Result<(), String> {
        if bytes.len() < 8 || &bytes[..4] != b"RMS1" {
            return Err("Invalid RMS serialization header".to_string());
        }
        let mut pos = 4;
        let num_stores =
            u32::from_le_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
                as usize;
        pos += 4;

        let mut parsed_stores = HashMap::new();

        for _ in 0..num_stores {
            if pos.checked_add(2).is_none_or(|end| end > bytes.len()) {
                return Err("Truncated store name length in RMS stream".to_string());
            }
            let name_len = u16::from_le_bytes([bytes[pos], bytes[pos + 1]]) as usize;
            pos += 2;
            if pos.checked_add(name_len).is_none_or(|end| end > bytes.len()) {
                return Err("Truncated store name in RMS stream".to_string());
            }
            let name = String::from_utf8(bytes[pos..pos + name_len].to_vec())
                .map_err(|e| format!("Invalid UTF-8 store name: {}", e))?;
            pos += name_len;

            if pos.checked_add(8).is_none_or(|end| end > bytes.len()) {
                return Err("Truncated store metadata in RMS stream".to_string());
            }
            let next_id =
                i32::from_le_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]);
            pos += 4;
            let num_records =
                u32::from_le_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
                    as usize;
            pos += 4;

            let mut store = RecordStore::new(&name);
            store.next_id = next_id;

            for _ in 0..num_records {
                if pos.checked_add(8).is_none_or(|end| end > bytes.len()) {
                    return Err("Truncated record header in RMS stream".to_string());
                }
                let rec_id = i32::from_le_bytes([
                    bytes[pos],
                    bytes[pos + 1],
                    bytes[pos + 2],
                    bytes[pos + 3],
                ]);
                pos += 4;
                let rec_len = u32::from_le_bytes([
                    bytes[pos],
                    bytes[pos + 1],
                    bytes[pos + 2],
                    bytes[pos + 3],
                ]) as usize;
                pos += 4;
                let rec_end = match pos.checked_add(rec_len) {
                    Some(end) if end <= bytes.len() => end,
                    _ => return Err("Truncated record payload in RMS stream".to_string()),
                };
                let data = bytes[pos..rec_end].to_vec();
                pos = rec_end;
                store.records.insert(rec_id, data);
            }

            parsed_stores.insert(name, store);
        }

        if pos != bytes.len() {
            return Err("Trailing unrecognized bytes in RMS stream".to_string());
        }

        self.stores = parsed_stores;
        Ok(())
    }

    /// Verifies round-trip integrity of RMS storage:
    /// 1. Tests round-trip serialization and deserialization of existing stores.
    /// 2. Performs a synthetic write-read-delete verification probe against an isolated store.
    pub fn verify_round_trip(&mut self) -> bool {
        // 1. If stores already have records, verify serialize/deserialize preserves them exactly
        let serialized = self.serialize();
        let mut probe_mgr = RmsManager::new();
        if probe_mgr.deserialize(&serialized).is_err() {
            return false;
        }

        // Verify all existing records match
        for (name, store) in &self.stores {
            if let Some(probe_store) = probe_mgr.stores.get(name) {
                if probe_store.records.len() != store.records.len() || probe_store.next_id != store.next_id {
                    return false;
                }
                for (&id, data) in &store.records {
                    if probe_store.get_record(id) != Some(data.as_slice()) {
                        return false;
                    }
                }
            } else {
                return false;
            }
        }

        // 2. Perform synthetic write-read-delete probe
        let probe_name = "__probe_store_test__";
        let test_payload = b"RMS_INTEGRITY_PROBE_2026_ROUNDTRIP";
        let rec_id = match self.open(probe_name, true) {
            Ok(store) => store.add_record(test_payload),
            Err(_) => return false,
        };

        // Read back from original store
        let read_back_match = if let Ok(store) = self.open(probe_name, false) {
            store.get_record(rec_id) == Some(&test_payload[..])
        } else {
            false
        };

        if !read_back_match {
            let _ = self.delete(probe_name);
            return false;
        }

        // Serialize with probe included, deserialize into fresh manager, assert probe presence and exact match
        let ser_probe = self.serialize();
        let mut second_mgr = RmsManager::new();
        if second_mgr.deserialize(&ser_probe).is_err() {
            let _ = self.delete(probe_name);
            return false;
        }

        let persistence_match = if let Ok(probe_st) = second_mgr.open(probe_name, false) {
            probe_st.get_record(rec_id) == Some(&test_payload[..])
        } else {
            false
        };

        // Clean up probe store from self
        let _ = self.delete(probe_name);

        persistence_match
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_creates_store_when_requested() {
        let mut rms = RmsManager::new();
        assert!(rms.open("data1", true).is_ok());
        assert_eq!(rms.names(), vec!["data1".to_string()]);
    }

    #[test]
    fn open_without_create_fails_on_missing_store() {
        let mut rms = RmsManager::new();
        assert!(rms.open("data1", false).is_err());
    }

    #[test]
    fn records_are_enumerable_in_id_order() {
        // Regression: RecordStore.enumerateRecords was missing entirely, so
        // RecordEnumeration.numRecords() NPE'd on a null receiver and killed
        // the game thread. The store itself must expose a stable, ordered id
        // list for the enumeration to iterate.
        let mut rms = RmsManager::new();
        let store = rms.open("data1", true).unwrap();
        let a = store.add_record(b"alpha");
        let b = store.add_record(b"beta");
        let c = store.add_record(b"gamma");
        assert_eq!(store.get_num_records(), 3);

        assert_eq!(store.ids(), vec![a, b, c]);

        assert_eq!(store.get_record(a), Some(&b"alpha"[..]));
        assert_eq!(store.get_record(c), Some(&b"gamma"[..]));
    }

    #[test]
    fn deleting_a_record_removes_it_from_enumeration() {
        let mut rms = RmsManager::new();
        let store = rms.open("data1", true).unwrap();
        let a = store.add_record(b"x");
        let b = store.add_record(b"y");
        assert!(store.delete_record(a));
        assert_eq!(store.ids(), vec![b]);
    }

    #[test]
    fn test_rms_record_id_lifecycle_never_reuses_deleted_id() {
        let mut rms = RmsManager::new();
        let store = rms.open("game_save", true).unwrap();

        // 1. Empty store has next_id = 1
        assert_eq!(store.get_next_record_id(), 1);
        assert_eq!(store.get_num_records(), 0);

        // 2. Add 3 records: IDs must be 1, 2, 3
        let id1 = store.add_record(b"rec1");
        assert_eq!(id1, 1);
        assert_eq!(store.get_next_record_id(), 2);

        let id2 = store.add_record(b"rec2");
        assert_eq!(id2, 2);
        assert_eq!(store.get_next_record_id(), 3);

        let id3 = store.add_record(b"rec3");
        assert_eq!(id3, 3);
        assert_eq!(store.get_next_record_id(), 4);
        assert_eq!(store.get_num_records(), 3);

        // 3. Delete middle record 2: next_id must remain 4 (never reused!)
        assert!(store.delete_record(id2));
        assert_eq!(store.get_num_records(), 2);
        assert_eq!(store.get_next_record_id(), 4);

        // 4. Delete last record 3: next_id must still remain 4!
        assert!(store.delete_record(id3));
        assert_eq!(store.get_num_records(), 1);
        assert_eq!(store.get_next_record_id(), 4);

        // 5. Delete all records without deleting the store: next_id does not reset
        assert!(store.delete_record(id1));
        assert_eq!(store.get_num_records(), 0);
        assert_eq!(store.get_next_record_id(), 4);

        // 6. Adding a new record after deletions gets next_id 4
        let id4 = store.add_record(b"rec4");
        assert_eq!(id4, 4);
        assert_eq!(store.get_next_record_id(), 5);

        // 7. Delete store and create new store: starts sequence from 1
        assert!(rms.delete("game_save"));
        let new_store = rms.open("game_save", true).unwrap();
        assert_eq!(new_store.get_next_record_id(), 1);
        assert_eq!(new_store.get_num_records(), 0);
    }

    #[test]
    fn test_rms_failed_operations_do_not_mutate_state() {
        let mut store = RecordStore::new("test");
        let id = store.add_record(b"valid");
        assert_eq!(store.get_num_records(), 1);
        let orig_version = store.version;

        // Invalid record ID access/delete/set
        assert_eq!(store.get_record(999), None);
        assert!(!store.delete_record(999));
        assert!(!store.set_record(999, b"data"));

        // State remains completely intact
        assert_eq!(store.get_num_records(), 1);
        assert_eq!(store.version, orig_version);
        assert_eq!(store.get_record(id), Some(&b"valid"[..]));
    }

    #[test]
    fn test_rms_serialization_roundtrip_preserves_next_id_and_records() {
        let mut rms = RmsManager::new();
        {
            let store = rms.open("profile", true).unwrap();
            store.add_record(b"slot1");
            let id2 = store.add_record(b"slot2");
            store.delete_record(id2);
            assert_eq!(store.get_next_record_id(), 3);
        }

        // Serialize
        let bytes = rms.serialize();
        assert!(!bytes.is_empty());

        // Deserialize into fresh manager
        let mut rms2 = RmsManager::new();
        assert!(rms2.deserialize(&bytes).is_ok());

        let restored = rms2.open("profile", false).unwrap();
        assert_eq!(restored.get_num_records(), 1);
        assert_eq!(
            restored.get_next_record_id(),
            3,
            "next_id must be restored across sessions"
        );
        assert_eq!(restored.get_record(1), Some(&b"slot1"[..]));
    }

    #[test]
    fn test_rms_verify_round_trip_success() {
        let mut rms = RmsManager::new();
        // Probe empty manager
        assert!(rms.verify_round_trip());

        // Now populate with real records and re-verify
        {
            let store = rms.open("progress", true).unwrap();
            store.add_record(b"level=5;score=12000;inventory=[1,4,9]");
            store.add_record(b"checksum=0xABCDEF");
        }
        assert!(rms.verify_round_trip());

        // Stores and records remain intact after probe cleanup
        let st = rms.open("progress", false).unwrap();
        assert_eq!(st.get_num_records(), 2);
        assert_eq!(st.get_record(1), Some(&b"level=5;score=12000;inventory=[1,4,9]"[..]));
    }

    #[test]
    fn test_rms_deserialize_malformed_truncated_rejected() {
        let mut rms = RmsManager::new();
        // 1. Invalid magic
        assert!(rms.deserialize(b"BAD1\x00\x00\x00\x00").is_err());
        // 2. Short header (< 8 bytes)
        assert!(rms.deserialize(b"RMS1\x00\x00").is_err());

        // Create valid serialized stream
        let mut valid_rms = RmsManager::new();
        {
            let st = valid_rms.open("game_save", true).unwrap();
            st.add_record(b"player_checkpoint_data_payload_12345");
        }
        let valid_bytes = valid_rms.serialize();

        // 3. Truncated at various byte offsets
        for cut in 4..valid_bytes.len() - 1 {
            assert!(
                rms.deserialize(&valid_bytes[..cut]).is_err(),
                "Truncated stream at byte {} must be rejected as Err",
                cut
            );
        }

        // 4. Trailing corrupt bytes appended
        let mut corrupt_trailing = valid_bytes.clone();
        corrupt_trailing.extend_from_slice(b"EXTRA_CORRUPT_BYTES");
        assert!(rms.deserialize(&corrupt_trailing).is_err());
    }

    #[test]
    fn test_rms_crud_and_enumeration() {
        let mut rms = RmsManager::new();
        let store = rms.open("scores", true).unwrap();
        assert_eq!(store.get_num_records(), 0);

        // Add
        let id1 = store.add_record(b"Alice:100");
        let id2 = store.add_record(b"Bob:200");
        assert_eq!(id1, 1);
        assert_eq!(id2, 2);
        assert_eq!(store.get_num_records(), 2);

        // Read
        assert_eq!(store.get_record(id1), Some(&b"Alice:100"[..]));
        assert_eq!(store.get_record(id2), Some(&b"Bob:200"[..]));

        // Update
        assert!(store.set_record(id1, b"Alice:150"));
        assert_eq!(store.get_record(id1), Some(&b"Alice:150"[..]));

        // Enumerate
        let mut records: Vec<(i32, Vec<u8>)> = store.records.iter().map(|(&k, v)| (k, v.clone())).collect();
        records.sort_by_key(|r| r.0);
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].0, 1);
        assert_eq!(records[1].0, 2);

        // Delete
        assert!(store.delete_record(id1));
        assert_eq!(store.get_num_records(), 1);
        assert_eq!(store.get_record(id1), None);

        // Delete store
        assert!(rms.delete("scores"));
        assert!(rms.open("scores", false).is_err());
    }

    #[test]
    fn record_store_updates_last_modified_and_saturates_next_id() {
        let mut store = RecordStore::new("meta");
        assert_eq!(store.last_modified, 0);
        let id = store.add_record(b"ok");
        assert_eq!(id, 1);
        assert!(store.last_modified > 0);
        let prev_mod = store.last_modified;
        assert!(store.set_record(id, b"ok2"));
        assert!(store.last_modified > prev_mod);

        store.next_id = i32::MAX;
        let _ = store.add_record(b"max");
        assert_eq!(store.next_id, i32::MAX);
    }
}
