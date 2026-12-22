// /llm_harness/tests/web_page_steps.js
// A stand-in browser page and server answers for ui.html's own script, and the clicks web_page_test.py checks. PAGE below is replaced by that script.
var OUT=[],CALLS=[],HANDLERS={},EL={},FAILNEXT='';
function check(n,ok,x){OUT.push((ok?'PASS ':'FAIL ')+n+(ok?'':'\n   '+String(x).slice(0,900)));}
function mk(id){
 var cl={};
 return {id:id,innerHTML:'',textContent:'',value:'',style:{},clientWidth:900,clientHeight:600,scrollWidth:900,scrollHeight:600,offsetWidth:100,offsetHeight:30,offsetTop:0,offsetLeft:0,
  classList:{add:function(c){cl[c]=1;},remove:function(c){delete cl[c];},toggle:function(c,v){if(v===undefined)v=!cl[c];if(v)cl[c]=1;else delete cl[c];return v;},contains:function(c){return !!cl[c];}},
  addEventListener:function(){},setAttribute:function(){},getAttribute:function(){return null;},appendChild:function(){},remove:function(){},focus:function(){document.activeElement=this;},blur:function(){},
  querySelector:function(s){return mk(s);},querySelectorAll:function(){return [];},closest:function(){return null;},children:[],getBoundingClientRect:function(){return {left:0,top:0,width:900,height:600,right:900,bottom:600};}};
}
var document={activeElement:null,body:mk('body'),documentElement:mk('html'),getElementById:function(id){return EL[id]||(EL[id]=mk(id));},querySelector:function(){return null;},querySelectorAll:function(){return [];},createElement:mk,createElementNS:function(n,t){return mk(t);},addEventListener:function(k,f){(HANDLERS[k]=HANDLERS[k]||[]).push(f);}};
var window={innerWidth:1200,innerHeight:800,addEventListener:function(){},confirm:function(){return true;},__HARNESS_API__:{live:true,token:'t'}};
var location={hash:'#settings',pathname:'/',search:''},history={replaceState:function(){}},localStorage={getItem:function(){return null;},setItem:function(){}},navigator={},performance={now:function(){return 0;}},POLL=null;
var setTimeout=function(){return 1;},clearTimeout=function(){},setInterval=function(f){POLL=f;return 1;},requestAnimationFrame=function(f){f(0);return 1;},cancelAnimationFrame=function(){};
var PROJ={workspace:'/w/one',project:'one',branch:'main',sessions:[],notes:[],messages:[],waiting:[],contracts:[],desk_done:[],settings:{work_mode:'solo',portable_sessions:'on',steward:false},trust:{commits:[]},goal:'g',is_current:true};
var SW={compact:'on',auto:'off',step:'off',experimental_context:'on',session_surgery:'shadow'},AL={own:[],defaults_on:true,defaults:['cargo  test *']};
function answer(path,b){
 if(path==='/api/projects')return [PROJ];
 if(path==='/api/switches'){if(b)SW[b.name]=b.value;return {result:SW};}
 if(path==='/api/allowlist'){if(b&&b.action==='add')AL.own.push(b.program+'  '+b.args);if(b&&b.action==='clear')AL.own=[];return {result:AL};}
 if(path==='/api/kb/search')return {result:{found:1,hits:[{id:'k1',technology:'rust',symptom:'<b>sticks</b>',fix:'oil'}]}};
 if(path==='/api/tree-check')return {result:{missing:['/gone.txt'],undocumented:[],badly_formatted:2}};
 if(path==='/api/unfinished')return {result:'  worker | aim: <x>'};
 return {};
}
var fetch=function(path,o){
 CALLS.push(o.method+' '+path+(o.body?' '+o.body:''));
 var bad=FAILNEXT===path;if(bad)FAILNEXT='';
 var txt=JSON.stringify(bad?{error:'<refused>'}:answer(path,o.body?JSON.parse(o.body):null));
 return Promise.resolve({ok:!bad,status:bad?400:200,text:function(){return Promise.resolve(txt);}});
};
function click(act,at){var el=mk('b');el.getAttribute=function(k){return k==='data-act'?act:at&&at[k]!==undefined?at[k]:null;};el.closest=function(){return el;};HANDLERS.click.forEach(function(f){f({target:el,preventDefault:function(){}});});}
function tools(){return EL.toolsGrid.innerHTML;}
async function settle(){for(var i=0;i<60;i++)await null;}

PAGE

async function steps(){
 await settle();
 check('the page loads its project',EL.toolsGrid,'the page says: '+(EL.upd&&EL.upd.textContent));
 check('settings show the five switches with their values',(tools().match(/data-act="sw-set"/g)||[]).length===11&&/class="on" data-act="sw-set" data-k="session_surgery" data-v="shadow"/.test(tools())&&/class="on" data-act="sw-set" data-k="step" data-v="off"/.test(tools()),tools());
 check('and the built-in programs',tools().indexOf('cargo  test *')>0&&tools().indexOf('No programs of your own yet')>0,tools());
 click('sw-set',{'data-k':'step','data-v':'on'});await settle();
 check('a switch click is sent and shown',CALLS.indexOf('POST /api/switches {"name":"step","value":"on"}')>=0&&/class="on" data-act="sw-set" data-k="step" data-v="on"/.test(tools()),tools());
 EL.alExe.value='pytest';EL.alArgs.value='-q *';EL.kbIn.value='half typed';click('al-add');await settle();
 check('a program is added, its fields emptied, other typing kept',tools().indexOf('pytest  -q *')>0&&EL.alExe.value===''&&EL.kbIn.value==='half typed',tools());
 FAILNEXT='/api/allowlist';EL.alExe.value='bad one';click('al-add');await settle();
 check('a refusal is shown escaped; the list and the typing stay',tools().indexOf('&lt;refused&gt;')>0&&tools().indexOf('pytest  -q *')>0&&EL.alExe.value==='bad one',tools());
 click('al-clear');click('tree-run');HANDLERS.keydown.forEach(function(f){f({key:'Enter',target:EL.kbIn,preventDefault:function(){}});});await settle();
 check('the list is cleared',tools().indexOf('No programs of your own yet')>0,tools());
 check('Enter searches, and results are escaped',CALLS.indexOf('POST /api/kb/search {"query":"half typed"}')>=0&&tools().indexOf('&lt;b&gt;sticks')>0,tools());
 check('the tree check lists its findings',tools().indexOf('1 in the tree but not on disk')>0&&tools().indexOf('2 badly formatted')>0,tools());
 var n=CALLS.length;EL.toolsGrid.innerHTML='untouched';POLL();await settle();
 check('a poll neither redraws the panels nor asks again',tools()==='untouched'&&CALLS.length===n+1,CALLS.slice(n));
 n=CALLS.length;PROJ.workspace='/w/two';POLL();await settle();
 check('another project loads its own values',CALLS.slice(n).indexOf('GET /api/switches')>0&&tools().indexOf('sticks')<0,CALLS.slice(n));
 click('unf-open');
 check('the unfinished-work drawer opens at once',EL.dIn.innerHTML.indexOf('Looking...')>0&&EL.drawer.classList.contains('open'),EL.dIn.innerHTML);
 await settle();
 check('and then lists the work, escaped',EL.dIn.innerHTML.indexOf('aim: &lt;x&gt;')>0,EL.dIn.innerHTML);
 click('go',{'data-view':'sessions'});click('drawer-close');click('go',{'data-view':'trust'});click('go',{'data-view':'settings'});await settle();
 check('the other screens still draw',EL.trustGrid.innerHTML.length>100&&EL.settingsGrid.innerHTML.length>100&&!EL.drawer.classList.contains('open'));
}
steps().catch(function(e){check('the page script runs',false,e&&e.stack||e);}).then(function(){if(typeof console!=='undefined')console.log(OUT.join('\n'));});
