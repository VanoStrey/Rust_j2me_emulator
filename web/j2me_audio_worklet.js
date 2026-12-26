/**
 * J2ME AUDIO WORKLET PROCESSOR
 * Dedicated real-time audio thread processor for zero-stutter WebAudio synthesis
 */

class J2meAudioProcessor extends AudioWorkletProcessor {
  constructor() {
    super();
    // 16K samples circular ring buffer (~370 ms capacity at 44.1 kHz)
    this.ringBuffer = new Float32Array(16384);
    this.writePos = 0;
    this.readPos = 0;
    this.buffered = 0;
    this.prebuffered = false;
    this.lastSample = 0.0;

    this.port.onmessage = (event) => {
      const data = event.data;
      if (data && data.samples) {
        const samples = data.samples;
        const len = samples.length;
        if (len >= 16384) {
          this.ringBuffer.set(samples.subarray(len - 16384));
          this.writePos = 0;
          this.readPos = 0;
          this.buffered = 16384;
        } else if (len > 0) {
          const firstPart = Math.min(len, 16384 - this.writePos);
          this.ringBuffer.set(samples.subarray(0, firstPart), this.writePos);
          if (firstPart < len) {
            this.ringBuffer.set(samples.subarray(firstPart), 0);
          }
          this.writePos = (this.writePos + len) & 16383;
          if (this.buffered + len > 16384) {
            // Ring buffer wrapped: keep readPos aligned with oldest valid sample
            this.readPos = this.writePos;
            this.buffered = 16384;
          } else {
            this.buffered += len;
          }
        }

        // Prebuffer threshold (~90ms = 4096 samples at 44.1/48 kHz)
        // Prevents rhythmic underrun crackling on 20 FPS / mobile jittery ticks.
        if (!this.prebuffered && this.buffered >= 4096) {
          this.prebuffered = true;
        }
      } else if (data && data.type === 'clear') {
        this.writePos = 0;
        this.readPos = 0;
        this.buffered = 0;
        this.prebuffered = false;
        this.lastSample = 0.0;
        this.ringBuffer.fill(0);
      }
    };
  }

  process(inputs, outputs) {
    const output = outputs[0];
    if (!output || output.length === 0) return true;
    const channel = output[0];
    const len = channel.length;

    if (!this.prebuffered || this.buffered < len) {
      let written = 0;
      if (this.prebuffered && this.buffered > 0) {
        written = this.buffered;
        const firstPart = Math.min(written, 16384 - this.readPos);
        channel.set(this.ringBuffer.subarray(this.readPos, this.readPos + firstPart), 0);
        if (firstPart < written) {
          channel.set(this.ringBuffer.subarray(0, written - firstPart), firstPart);
        }
        this.readPos = (this.readPos + written) & 16383;
        this.lastSample = channel[written - 1];
        this.buffered = 0;
      }
      if (Math.abs(this.lastSample) > 0.0001) {
        const fadeLen = Math.min(64, len - written);
        for (let i = 0; i < fadeLen; i++) {
          channel[written + i] = this.lastSample * (1.0 - (i + 1) / fadeLen);
        }
        for (let i = written + fadeLen; i < len; i++) {
          channel[i] = 0.0;
        }
        this.lastSample = 0.0;
      } else {
        channel.fill(0.0, written);
      }
      if (this.buffered === 0) {
        this.prebuffered = false;
      }
      if (output.length > 1) {
        output[1].set(channel);
      }
      return true;
    }

    // Drain from ring buffer via block TypedArray.set with wrap-around
    const firstPart = Math.min(len, 16384 - this.readPos);
    channel.set(this.ringBuffer.subarray(this.readPos, this.readPos + firstPart), 0);
    if (firstPart < len) {
      channel.set(this.ringBuffer.subarray(0, len - firstPart), firstPart);
    }
    this.readPos = (this.readPos + len) & 16383;
    this.buffered -= len;
    if (len > 0) {
      this.lastSample = channel[len - 1];
    }

    // Discard stale excess only if queue grew beyond ~256ms (12288 samples)
    // and crossfade smoothly at the head to eliminate hard-jump clicks.
    if (this.buffered > 12288) {
      const targetBuffered = 6144;
      const excess = this.buffered - targetBuffered;
      this.readPos = (this.readPos + excess) & 16383;
      this.buffered = targetBuffered;
      const fadeLen = Math.min(64, this.buffered);
      for (let i = 0; i < fadeLen; i++) {
        const idx = (this.readPos + i) & 16383;
        const t = (i + 1) / fadeLen;
        this.ringBuffer[idx] = this.lastSample * (1.0 - t) + this.ringBuffer[idx] * t;
      }
    }

    // Mirror to stereo right channel if available
    if (output.length > 1) {
      output[1].set(channel);
    }

    return true;
  }
}

registerProcessor('j2me-audio-processor', J2meAudioProcessor);
