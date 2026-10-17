use super::*;

impl Default for MicMeterState {
    fn default() -> Self {
        Self {
            enabled: false,
            device: None,
            gain: 1.0,
            handle: None,
        }
    }
}

impl MicMeterState {
    pub(super) fn configure(
        &mut self,
        enabled: bool,
        device: Option<String>,
        gain: f32,
        can_run: bool,
    ) -> Result<(), String> {
        if self.enabled == enabled && self.device == device {
            self.gain = gain;
            if enabled && can_run && self.handle.is_none() {
                self.resume()?;
            }
            return Ok(());
        }
        self.pause();
        self.enabled = enabled;
        self.device = device;
        self.gain = gain;
        if enabled && can_run {
            self.resume()?;
        }
        Ok(())
    }

    pub(super) fn pause(&mut self) {
        if let Some(handle) = self.handle.take() {
            handle.stop();
        }
    }

    pub(super) fn resume(&mut self) -> Result<(), String> {
        if self.enabled && self.handle.is_none() {
            self.handle = Some(
                kelios_engine::spawn_mic_meter(self.device.clone())
                    .map_err(|err| format!("could not start microphone meter: {err:#}"))?,
            );
        }
        Ok(())
    }

    pub(super) fn level(&self) -> f32 {
        (self.handle.as_ref().map_or(0.0, |handle| handle.level()) * self.gain).clamp(0.0, 1.0)
    }
}

impl Default for SystemMeterState {
    fn default() -> Self {
        Self {
            enabled: false,
            device: None,
            gain: 1.0,
            handle: None,
        }
    }
}

impl SystemMeterState {
    pub(super) fn configure(
        &mut self,
        enabled: bool,
        device: Option<String>,
        gain: f32,
        can_run: bool,
    ) -> Result<(), String> {
        if self.enabled == enabled && self.device == device {
            self.gain = gain;
            if enabled && can_run && self.handle.is_none() {
                self.resume()?;
            }
            return Ok(());
        }
        self.pause();
        self.enabled = enabled;
        self.device = device;
        self.gain = gain;
        if enabled && can_run {
            self.resume()?;
        }
        Ok(())
    }

    pub(super) fn pause(&mut self) {
        if let Some(handle) = self.handle.take() {
            handle.stop();
        }
    }

    pub(super) fn resume(&mut self) -> Result<(), String> {
        if self.enabled && self.handle.is_none() {
            self.handle = Some(
                kelios_engine::spawn_system_meter(self.device.clone())
                    .map_err(|err| format!("could not start system audio meter: {err:#}"))?,
            );
        }
        Ok(())
    }

    pub(super) fn level(&self) -> f32 {
        (self.handle.as_ref().map_or(0.0, |handle| handle.level()) * self.gain).clamp(0.0, 1.0)
    }
}
