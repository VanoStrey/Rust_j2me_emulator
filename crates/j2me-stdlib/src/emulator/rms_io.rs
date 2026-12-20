use super::J2meEmulator;

impl J2meEmulator {
    pub fn export_rms(&self) -> Vec<u8> {
        self.context.rms.serialize()
    }

    pub fn import_rms(&mut self, data: &[u8]) -> Result<(), String> {
        self.context.rms.deserialize(data)
    }
}
