// Plays interleaved stereo samples from a ring buffer on the audio thread.

const CAPACITY = 1 << 14; // frames
const REPORT_EVERY = 16; // blocks of 128 frames

class Player extends AudioWorkletProcessor {
  constructor({ processorOptions }) {
    super();
    this.target = processorOptions.target;
    this.ring = new Float32Array(CAPACITY * 2);
    this.read = 0;
    this.length = 0;
    this.waiting = true;
    this.blocks = 0;
    this.port.onmessage = ({ data }) => this.push(data);
  }

  push(samples) {
    const frames = samples.length / 2;
    for (let i = 0; i < samples.length; i++) {
      this.ring[((this.read + this.length) * 2 + i) % this.ring.length] = samples[i];
    }
    this.length += frames;
    // Too far behind the picture: skip ahead.
    if (this.length > this.target * 3) {
      const skip = this.length - this.target;
      this.read = (this.read + skip) % CAPACITY;
      this.length = this.target;
    }
  }

  process(_inputs, [[left, right]]) {
    // After running dry, refill first instead of crackling.
    if (this.waiting && this.length >= this.target) this.waiting = false;
    if (!this.waiting) {
      const frames = Math.min(left.length, this.length);
      for (let i = 0; i < frames; i++) {
        const at = ((this.read + i) % CAPACITY) * 2;
        left[i] = this.ring[at];
        if (right) right[i] = this.ring[at + 1];
      }
      this.read = (this.read + frames) % CAPACITY;
      this.length -= frames;
      this.waiting = this.length === 0;
    }
    if (++this.blocks % REPORT_EVERY === 0) this.port.postMessage(this.length);
    return true;
  }
}

registerProcessor("rustboy-player", Player);
