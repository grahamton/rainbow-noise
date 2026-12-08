const $ = id => document.getElementById(id);
const colors = ['white','brown','green'];
const values = {white:1,brown:0,green:0,volume:0.12,warmth:0,drift:0};
let context, source, gain, busy=false;
function update() {
  for (const [key,val] of Object.entries(values)) {
    if (key==='drift') continue;
    $(key).value = Math.round(100*val);
    $(key+'Value').textContent = $(key).value+'%';
  }
  for (const button of document.querySelectorAll('[data-color]'))
    button.setAttribute('aria-pressed', String(colors.every(k=>values[k]===Number(k===button.dataset.color))));
  source?.port.postMessage(values);
}
for (const key of [...colors,'volume','warmth']) {
  const row=document.createElement('div');
  row.className='slider';
  const label=key[0].toUpperCase()+key.slice(1);
  row.innerHTML='<label for="'+key+'">'+label+'</label><input type="range" id="'+key+'" min="0" max="100"><output id="'+key+'Value" for="'+key+'"></output>';
  $(colors.includes(key)?'mix':'sound').append(row);
  $(key).oninput=e=>{values[key]=Number(e.target.value)/100;update()};
}
for (const button of document.querySelectorAll('[data-color]'))
  button.onclick=()=>{for(const k of colors) values[k]=Number(k===button.dataset.color);update()};
$('drift').onchange=e=>{values.drift=Number(e.target.checked);update()};
update();
async function closeAudio() {
  const old=context;
  context=source=gain=null;
  if(old && old.state!=='closed') await old.close();
  $('play').textContent='Play';
}
$('play').onclick=async()=>{
  if(busy) return;
  busy=true;
  $('play').disabled=true;
  try {
    if(context && context.state==='running') {
      const now=context.currentTime;
      gain.gain.cancelAndHoldAtTime(now);
      gain.gain.linearRampToValueAtTime(0,now+0.06);
      await new Promise(resolve=>setTimeout(resolve,100));
      await closeAudio();
      $('status').textContent='Stopped';
    } else if(context) {
      await context.resume();
    } else {
      if(!window.isSecureContext || !window.AudioContext) throw Error('Open in a browser on HTTPS or localhost.');
      context=new AudioContext();
      await context.resume();
      if(!context.audioWorklet) throw Error('This browser needs AudioWorklet support.');
      await context.audioWorklet.addModule('./worklet.mjs');
      const seed=crypto.getRandomValues(new Uint32Array(1))[0];
      source=new AudioWorkletNode(context,'rainbow-noise',{numberOfInputs:0,numberOfOutputs:1,outputChannelCount:[1],processorOptions:{seed,controls:values}});
      gain=context.createGain();
      gain.gain.value=0;
      source.connect(gain).connect(context.destination);
      gain.gain.linearRampToValueAtTime(1,context.currentTime+0.12);
      const active=context;
      source.onprocessorerror=async()=>{
        if(context===active){await closeAudio();$('status').textContent='Audio stopped. Press Play to retry.'}
      };
      context.onstatechange=()=>{
        if(context!==active) return;
        const running=active.state==='running';
        $('status').textContent=running?'Playing':'Paused by device';
        $('play').textContent=running?'Stop':'Resume';
      };
    }
    if(context) context.onstatechange();
  } catch(error) {
    await closeAudio();
    $('status').textContent=error.message;
  } finally {busy=false;$('play').disabled=false}
};
