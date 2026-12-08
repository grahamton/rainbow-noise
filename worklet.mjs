import { Noise } from './dsp.mjs';

class Generator extends AudioWorkletProcessor {
  constructor(options) {
    super();
    const opts = options.processorOptions || {};
    this.engine = new Noise(sampleRate, opts.seed, opts.controls);
    this.meterEnabled = Boolean(opts.meterEnabled);
    this.meterSumSq = 0;
    this.meterCount = 0;
    this.meterInterval = Math.max(128, Math.round(sampleRate / 20));
    this.timerTotalFrames = 0;
    this.timerFadeFrames = 0;
    this.timerActive = false;

    this.port.onmessage = e => {
      const msg = e.data;
      if (!msg || typeof msg !== 'object') return;
      if (msg.type === 'controls') {
        this.engine.set(msg.values);
      } else if (msg.type === 'meter') {
        this.meterEnabled = Boolean(msg.enabled);
        if (!this.meterEnabled) {
          this.meterSumSq = 0;
          this.meterCount = 0;
        }
      } else if (msg.type === 'timer') {
        if (Number.isFinite(msg.remainingSec) && msg.remainingSec > 0) {
          this.timerTotalFrames = Math.max(1, Math.round(msg.remainingSec * sampleRate));
          this.timerFadeFrames = Math.max(1, Math.round((msg.fadeSec ?? 30) * sampleRate));
          this.timerActive = true;
        } else {
          this.timerActive = false;
          this.timerTotalFrames = 0;
        }
      } else {
        this.engine.set(msg);
      }
    };
  }

  process(inputs, outputs) {
    const out = outputs[0][0];
    if (!out) return true;
    this.engine.render(out);

    if (this.timerActive) {
      for (let i = 0; i < out.length; i++) {
        if (this.timerTotalFrames <= 0) {
          out[i] = 0;
        } else {
          if (this.timerTotalFrames <= this.timerFadeFrames) {
            out[i] *= this.timerTotalFrames / this.timerFadeFrames;
          }
          this.timerTotalFrames--;
        }
      }
      if (this.timerTotalFrames <= 0) {
        this.timerActive = false;
        this.port.postMessage({ type: 'timer-ended' });
      }
    }

    if (this.meterEnabled) {
      for (let i = 0; i < out.length; i++) {
        this.meterSumSq += out[i] * out[i];
      }
      this.meterCount += out.length;
      if (this.meterCount >= this.meterInterval) {
        const rms = Math.sqrt(this.meterSumSq / this.meterCount);
        this.port.postMessage({ type: 'meter', rms });
        this.meterSumSq = 0;
        this.meterCount = 0;
      }
    }

    return true;
  }
}

registerProcessor('rainbow-noise', Generator);
