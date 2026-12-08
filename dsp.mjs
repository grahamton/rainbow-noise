// Mono sample engine. All filter and random state persists across render calls.
export class Noise {
  constructor(rate, seed) {
    this.seed = seed >>> 0;
    this.rate = rate;
    const pole = hz => 1 - Math.exp(-2 * Math.PI * hz / rate);
    this.leak = pole(32);
    this.dc = pole(18);
    this.scale = Math.sqrt((2 - this.leak) / this.leak);
    this.smooth = pole(5);
    this.slow = pole(0.08);
    this.brown = this.sub = this.motion = this.goal = this.count = 0;
    this.green = this.band(500, 0.72);
    this.bass = this.band(130, 1.15);
    this.target = {white:1,brown:0,green:0,warmth:0,drift:0,volume:0.12};
    this.current = {...this.target};
  }
  band(hz,q) {
    const w = 2*Math.PI*hz/this.rate, a = Math.sin(w)/(2*q);
    return {b:a/(1+a), a1:-2*Math.cos(w)/(1+a), a2:(1-a)/(1+a), s1:0,s2:0,
      scale:Math.sqrt((1+a)/a)};
  }
  filter(f,x) {
    const y = f.b*x + f.s1;
    f.s1 = f.s2 - f.a1*y;
    f.s2 = -f.b*x - f.a2*y;
    return y*f.scale;
  }
  random() {
    // Mulberry32: fixed-width unsigned arithmetic, every seed is valid.
    this.seed = (this.seed + 0x6D2B79F5) >>> 0;
    let x = Math.imul(this.seed ^ this.seed >>> 15, this.seed | 1);
    x ^= x + Math.imul(x ^ x >>> 7, x | 61);
    return ((x ^ x >>> 14) >>> 0)/2147483648 - 1;
  }
  set(values) {
    for (const k of Object.keys(this.target))
      if (Number.isFinite(values[k])) this.target[k] = Math.max(0, Math.min(1, values[k]));
  }
  render(out) {
    const c = this.current, t = this.target;
    for (let i=0;i<out.length;i++) {
      for (const k of controls) c[k] += (t[k]-c[k])*this.smooth;
      const x = this.random();
      this.brown += this.leak*(x-this.brown);
      this.sub += this.dc*(this.brown-this.sub);
      const green = this.filter(this.green,x), bass = this.filter(this.bass,x);
      if (--this.count <= 0) {
        this.goal = this.random();
        this.count = Math.round(this.rate*(4+2*this.random()));
      }
      this.motion += this.slow*(this.goal-this.motion);
      const sum = c.white+c.brown+c.green;
      const mix = (x*c.white + (this.brown-this.sub)*this.scale*c.brown + green*c.green)/Math.max(1,sum);
      const wave = (mix + 0.35*c.warmth*bass*Math.min(1,sum))*(1+0.045*c.drift*this.motion);
      out[i] = 0.72*c.volume*Math.tanh(0.36*wave);
    }
  }
}
const controls = ["white","brown","green","warmth","drift","volume"];
