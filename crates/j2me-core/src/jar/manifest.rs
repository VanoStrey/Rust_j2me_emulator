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

        for line in text.lines() {
            if line.is_empty() {
                continue;
            }
            if let Some(rest) = line.strip_prefix(' ').or_else(|| line.strip_prefix('\t')) {
                // Continuation line: strip single leading space per JAR manifest specification
                if current_key.is_some() {
                    current_val.push_str(rest.trim_end_matches('\r'));
                }
            } else {
                if let Some(key) = current_key.take() {
                    properties.insert(key, current_val.trim().to_string());
                    current_val.clear();
                }
                if let Some((k, v)) = line.split_once(':') {
                    current_key = Some(k.trim().to_string());
                    let v_clean = v.strip_prefix(' ').unwrap_or(v).trim_end_matches('\r');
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
