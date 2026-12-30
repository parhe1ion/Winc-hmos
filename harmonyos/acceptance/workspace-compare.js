const $ = id => document.getElementById(id);
const number = n => String(n).padStart(2,'0');
let active = 0;
function go(index){
 const target = steps[(index + steps.length) % steps.length][1];
 if(location.hash !== '#' + target) location.hash = target;
}
function menu(id, entries){
 $(id).replaceChildren(...entries.map(([name,index,chosen]) => {
   const button = document.createElement('button');
   button.textContent = name;
   if(chosen){button.className='current';button.setAttribute('aria-current','step')}
   button.onclick = () => go(index);
   return button;
 }));
}
function show(){
 const key = location.hash.slice(1);
 active = steps.findIndex(row => row[1]===key);
 if(active<0) active = Math.max(0,steps.findIndex(row => row[1]===initial));
 const [stage,file,,title,detail] = steps[active];
 menu('groups',stages.map((label,i)=>[label,steps.findIndex(row=>row[0]===i),i===stage]));
 menu('steps',steps.map((row,i)=>[row[2],i,i===active]).filter(([,i])=>steps[i][0]===stage));
 $('title').textContent=title;
 $('detail').textContent=detail;
 $('progress').textContent=number(active+1)+' / '+steps.length;
 for(const [id,dir,name] of [['mac','mac','Mac'],['ohos','device','鸿蒙 PC']]){
   const src=base+dir+'/'+file+'.png';
   const img=$(id).querySelector('img');
   img.alt=name+' · '+title;
   img.src=src;
   $(id).querySelector('a').href=src;
   $(id+'Source').href=src;
 }
}
function mode(slide){
 $('panes').classList.toggle('slide',slide);
 $('pair').setAttribute('aria-pressed',String(!slide));
 $('slide').setAttribute('aria-pressed',String(slide));
}
$('slider').oninput=event=>$('panes').style.setProperty('--divide',event.target.value+'%');
$('slide').onclick=()=>mode(true);
$('pair').onclick=()=>mode(false);
$('back').onclick=()=>go(active-1);
$('next').onclick=()=>go(active+1);
window.addEventListener('hashchange',show);
window.addEventListener('keydown',e=>{
 if(e.target===$('slider')||e.altKey||e.ctrlKey||e.metaKey) return;
 if(e.key==='ArrowLeft'||e.key==='ArrowRight'){e.preventDefault();go(active+(e.key==='ArrowLeft'?-1:1))}
});
show();
