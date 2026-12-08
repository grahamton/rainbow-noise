import assert from 'node:assert/strict';
import {Noise} from './dsp.mjs';
for(const rate of [44100,48000,96000]){
  const n=32768, blocks=16;
  for(const color of ['white','brown','green']){
    const e=new Noise(rate,123), config={white:0,brown:0,green:0,[color]:1,volume:1};
    e.set(config);
    e.render(new Float32Array(rate));
    // Windowed DFT samples at 9 frequencies per band, averaged over frames.
    const bands=[125,500,1000,2000,4000], powers=bands.map(()=>0);
    const out=new Float32Array(n);
    for(let block=0;block<blocks;block++){
      e.render(out);
      assert(out.every(x=>Number.isFinite(x)&&Math.abs(x)<=0.721));
      const windowed=out.map((v,i)=>v*(0.5-0.5*Math.cos(2*Math.PI*i/n)));
      bands.forEach((hz,j)=>{
        for(let k=-4;k<=4;k++){
          const angle=2*Math.PI*Math.round(hz*2**(k/20)*n/rate)/n;
          const coeff=2*Math.cos(angle);
          let a=0,b=0;
          for(const x of windowed){const y=x+coeff*a-b;b=a;a=y}
          powers[j]+=a*a+b*b-coeff*a*b;
        }
      });
    }
    const db=powers.map(p=>10*Math.log10(p/powers[1]));
    if(color==='white')assert(Math.max(...db)-Math.min(...db)<3);
    if(color==='brown')assert(db.slice(2).every((v,i)=>v-db[i+1]<-4 && v-db[i+1]>-8));
    if(color==='green')assert(db[0]<-5 && db[4]<-9 && db[2]<-1);
    console.log(rate,color,db.map(x=>x.toFixed(1)).join(' '));
  }
  const a=new Noise(rate,7), b=new Noise(rate,7);
  for(const e of [a,b])e.set({white:1,brown:1,green:1,volume:1,warmth:1,drift:1});
  const whole=new Float32Array(rate*5), split=new Float32Array(whole.length);
  a.render(whole);
  for(let i=0;i<split.length;i+=128)b.render(split.subarray(i,i+128));
  assert.deepEqual(whole,split);
  assert(whole.every(x=>Number.isFinite(x)&&Math.abs(x)<=0.721));
}
console.log('PASS: spectra, bounded samples, identical continuous and 128-frame renders.');
