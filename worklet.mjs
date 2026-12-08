import {Noise} from './dsp.mjs';
class Generator extends AudioWorkletProcessor {
  constructor(options) {
    super();
    this.engine = new Noise(sampleRate,options.processorOptions.seed);
    this.engine.set(options.processorOptions.controls);
    this.port.onmessage = e => this.engine.set(e.data);
  }
  process(inputs,outputs) {
    this.engine.render(outputs[0][0]);
    return true;
  }
}
registerProcessor('rainbow-noise',Generator);
