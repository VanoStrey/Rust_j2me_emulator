use std::collections::HashMap;

#[derive(Debug, Clone, Default)]
pub struct Manifest {
    pub properties: HashMap<String, String>,
}

impl Manifest {
    pub fn parse(text: &str) -> Self {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut properties = HashMap::new();
        let mut current_key: Option<String> = None;
        let mut current_val = String::new();
        let mut saw_blank_after_keys = false;

        for line in text.lines() {
            let trimmed_line = line.trim_end_matches('\r');
            if trimmed_line.is_empty() {
                if let Some(key) = current_key.take() {
                    properties.insert(key, current_val.trim().to_string());
                    current_val.clear();
                }
                if !properties.is_empty() {
                    saw_blank_after_keys = true;
                }
                continue;
            }
            if let Some(rest) = trimmed_line
                .strip_prefix(' ')
                .or_else(|| trimmed_line.strip_prefix('\t'))
            {
                // Continuation line: strip single leading space per JAR manifest specification
                if current_key.is_some() {
                    current_val.push_str(rest);
                }
            } else {
                if let Some(key) = current_key.take() {
                    properties.insert(key, current_val.trim().to_string());
                    current_val.clear();
                }
                if let Some((k, v)) = trimmed_line.split_once(':') {
                    let key_name = k.trim();
                    // Stop reading Main Section once a Per-Entry Section (`Name:`) starts
                    // after a blank line in a signed JAR manifest.
                    if saw_blank_after_keys && key_name.eq_ignore_ascii_case("Name") {
                        break;
                    }
                    saw_blank_after_keys = false;
                    current_key = Some(key_name.to_string());
                    let v_clean = v.strip_prefix(' ').unwrap_or(v);
                    current_val.push_str(v_clean);
                }
            }
        }
        if let Some(key) = current_key {
            properties.insert(key, current_val.trim().to_string());
        }

        Self { properties }
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        if let Some(v) = self.properties.get(key) {
            return Some(v.as_str());
        }
        self.properties
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }

    pub fn midlet_name(&self) -> Option<&str> {
        self.get("MIDlet-Name")
    }

    pub fn midlet_version(&self) -> Option<&str> {
        self.get("MIDlet-Version")
    }

    pub fn midlet_vendor(&self) -> Option<&str> {
        self.get("MIDlet-Vendor")
    }

    pub fn get_midlet_info(&self, index: usize) -> Option<(String, String, String)> {
        let key = format!("MIDlet-{}", index);
        let val = self.get(&key)?;
        let parts: Vec<&str> = val.split(',').map(|s| s.trim()).collect();
        if parts.len() >= 3 {
            Some((
                parts[0].to_string(),
                parts[1].to_string(),
                parts[parts.len() - 1].to_string(),
            ))
        } else if parts.len() == 2 {
            Some((parts[0].to_string(), String::new(), parts[1].to_string()))
        } else if parts.len() == 1 && !parts[0].is_empty() {
            Some((parts[0].to_string(), String::new(), parts[0].to_string()))
        } else {
            None
        }
    }

    pub fn get_primary_midlet_class(&self) -> Option<String> {
        if let Some((_, _, class_name)) = self.get_midlet_info(1) {
            return Some(class_name);
        }
        if let Some(c) = self.get("MIDlet-Class") {
            return Some(c.to_string());
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_main_section_at_signed_jar_per_entry_sections() {
        let text = concat!(
            "Manifest-Version: 1.0\r\n",
            "MIDlet-Name: SignedGame\r\n",
            "MIDlet-1: SignedGame, , com.game.Main\r\n",
            "\r\n",
            "Name: com/game/Main.class\r\n",
            "SHA1-Digest: abc123==\r\n",
            "MIDlet-Name: OverwrittenInPerEntry\r\n",
            "\r\n",
            "Name: res/bg.png\r\n",
            "SHA1-Digest: def456==\r\n",
        );
        let m = Manifest::parse(text);
        assert_eq!(m.midlet_name(), Some("SignedGame"));
        assert_eq!(
            m.get_primary_midlet_class().as_deref(),
            Some("com.game.Main")
        );
        assert_eq!(m.get("Name"), None);
        assert_eq!(m.get("SHA1-Digest"), None);
    }

    #[test]
    fn tolerates_blank_line_inside_main_section_without_name_header() {
        let text = concat!(
            "Manifest-Version: 1.0\r\n",
            "\r\n",
            "MIDlet-Name: QuirkyGame\r\n",
            "MIDlet-1: QuirkyGame, , Main\r\n",
        );
        let m = Manifest::parse(text);
        assert_eq!(m.midlet_name(), Some("QuirkyGame"));
        assert_eq!(m.get_primary_midlet_class().as_deref(), Some("Main"));
    }
}
