// /llm_harness/tests/web_page_steps.js
// A stand-in browser page and server answers for ui.html's own script, and the clicks web_page_test.py checks. PAGE below is replaced by that script.
var OUT=[],CALLS=[],HANDLERS={},EL={},FAILNEXT='';
function check(n,ok,x){OUT.push((ok?'PASS ':'FAIL ')+n+(ok?'':'\n   '+String(x).slice(0,900)));}
function mk(id){
 var cl={};
 return {id:id,dataset:{},animate:function(){return {cancel:function(){},finished:Promise.resolve()};},innerHTML:'',textContent:'',value:'',style:{setProperty:function(){}},clientWidth:900,clientHeight:600,scrollWidth:900,scrollHeight:600,offsetWidth:100,offsetHeight:30,offsetTop:0,offsetLeft:0,
  classList:{add:function(c){cl[c]=1;},remove:function(c){delete cl[c];},toggle:function(c,v){if(v===undefined)v=!cl[c];if(v)cl[c]=1;else delete cl[c];return v;},contains:function(c){return !!cl[c];}},
  addEventListener:function(){},setAttribute:function(){},getAttribute:function(){return null;},appendChild:function(){},insertBefore:function(){},get firstChild(){return mk('first');},remove:function(){},focus:function(){document.activeElement=this;},blur:function(){},
  querySelector:function(s){return mk(s);},querySelectorAll:function(){return [];},closest:function(){return null;},children:[],getBoundingClientRect:function(){return {left:0,top:0,width:900,height:600,right:900,bottom:600};}};
}
var document={activeElement:null,body:mk('body'),documentElement:mk('html'),getElementById:function(id){return EL[id]||(EL[id]=mk(id));},querySelector:function(){return null;},querySelectorAll:function(){return [];},createElement:mk,createElementNS:function(n,t){return mk(t);},addEventListener:function(k,f){(HANDLERS[k]=HANDLERS[k]||[]).push(f);}};
var window={innerWidth:1200,innerHeight:800,addEventListener:function(){},confirm:function(){return true;},__HARNESS_API__:{live:true,token:'t'}};
var location={hash:'#settings',pathname:'/',search:''},history={replaceState:function(){}},localStorage={getItem:function(){return null;},setItem:function(){}},navigator={},performance={now:function(){return 0;}},POLL=null;
var setTimeout=function(){return 1;},clearTimeout=function(){},setInterval=function(f){POLL=f;return 1;},FRAME=0,requestAnimationFrame=function(f){if(!FRAME){FRAME=1;try{f(0);}finally{FRAME=0;}}return 1;},cancelAnimationFrame=function(){};
var MutationObserver=function(){this.observe=this.disconnect=function(){};},ResizeObserver=MutationObserver,IntersectionObserver=MutationObserver;
var PROJ={workspace:'/w/one',project:'one',branch:'main',sessions:[],notes:[],messages:[],waiting:[],contracts:[],desk_done:[],settings:{work_mode:'solo',portable_sessions:'on',steward:false},trust:{commits:[]},goal:'g',is_current:true};
var SW={compact:'on',auto:'off',step:'off',experimental_context:'on',session_surgery:'shadow'},AL={own:[],defaults_on:true,defaults:['cargo  test *']};
var CHAT={name:'worker',aim:'a',brief:'',host:'',status:'waiting',roles:['worker'],lens:'',dirty_files:[],scope_paths:[],contract_ids:[],unclaimed:false,unread_in:0,unread_out:0,last_active_ms:0,last_script:'S-1'};
var ASK={key:'a:9-aaaaaa',id:'9-aaaaaa',kind:'ask',cat:'change',title:'\x1b[1;33mwaits\x1b[0m',waiting:true,running:false,console:false,review:false,choices:[],body:['\x1b[31mred <b>\x1b[0m plain'],out:[]},ENTRIES=[ASK];
var CTXW=[{n:1,began:'compacted',from:'S-8',to:'S-9',at:1,runs:2},{n:2,began:'',from:'S-1',to:'S-7',at:1,runs:7}];
function answer(path,b){
 if(path==='/api/projects')return [PROJ];
 if(path==='/api/switches'){if(b)SW[b.name]=b.value;return {result:SW};}
 if(path==='/api/allowlist'){if(b&&b.action==='add')AL.own.push(b.program+'  '+b.args);if(b&&b.action==='clear')AL.own=[];return {result:AL};}
 if(path==='/api/kb/search')return {result:{found:1,hits:[{id:'k1',technology:'rust',symptom:'<b>sticks</b>',fix:'oil'}]}};
 if(path==='/api/tree-check')return {result:{missing:['/gone.txt'],undocumented:[],badly_formatted:2}};
 if(path==='/api/context'){
  if(b.piece)return {result:{id:b.piece,text:'fn <main>()'}};
  if(b.window===2)return {result:{session:'worker',window:2,windows:CTXW,chars:4,tokens:1,kinds:[],older_dropped:true,uncounted:1}};
  return {result:{session:'worker',window:1,windows:CTXW,chars:4800,tokens:1200,older_dropped:false,uncounted:0,kinds:[{kind:'code',name:'Code read',chars:4800,tokens:1200,pieces:[{id:'S-9.2',run:'S-9',title:'/src/<a>.rs',part:'lines 1-9 of 90',chars:4800,flags:['file changed since']}]}]}};
 }
 if(path==='/api/unfinished')return {result:'  worker | aim: <x>'};
 if(path==='/api/desk/console')return {result:{desks:[{session:'worker',entries:ENTRIES}]}};
 if(path==='/api/desk/answer')return {result:{state:'started'}};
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
 await contextSteps();
 function sent(line){return CALLS.indexOf(line)>=0;}
 // Comment: the stand-in page keeps only whole draws, so closing and opening the console shows what an update in place would
 async function con(){click('node-con',{'data-sess':'worker'});await settle();click('node-con',{'data-sess':'worker'});await settle();return EL.treeNodes.innerHTML;}
 function typed(v){var i=mk('i');i.value=v;i.classList.add('n-con-in');i.getAttribute=function(){return 'worker';};HANDLERS.keydown.forEach(function(f){f({key:'Enter',target:i,preventDefault:function(){}});});return i;}
 PROJ.sessions=[CHAT];PROJ.waiting=[{id:'9-aaaaaa',session:'worker',command:'@LIST_DIR /',is_script:true,created_ms:1}];
 click('go',{'data-view':'sessions'});POLL();await settle();
 check('a chat that asks gets its console opened and filled',sent('POST /api/desk/console {"sessions":["worker"]}')&&EL.treeNodes.innerHTML.indexOf('class="n-con"')>0,EL.treeNodes.innerHTML);
 var h=await con();
 check('its rows keep their colours and are escaped',h.indexOf('<span style="color:#fca5a5;">red &lt;b&gt;</span> plain')>0,h);
 check('it asks, with both answers',h.indexOf('Approve? [y/n]')>0&&/data-key="y"[^>]*>Approve y</.test(h)&&/data-key="n"[^>]*>Deny n</.test(h),h);
 var line=typed('look at b.txt');await settle();
 check('a line typed there is told to the chat, and the field emptied',sent('POST /api/desk/tell {"session":"worker","text":"look at b.txt"}')&&line.value==='',CALLS.slice(-3));
 typed('stop');typed('r 2x');await settle();
 check('stop with nothing running asks nothing',!sent('POST /api/desk/answer {"session":"worker","id":"9-aaaaaa","key":"stop"}'),CALLS.slice(-3));
 typed('Y');await settle();
 check('y typed there answers the request',sent('POST /api/desk/answer {"session":"worker","id":"9-aaaaaa","key":"y"}'),CALLS.slice(-3));
 h=await con();
 check('an answered request offers no second answer',h.indexOf('approved: running...')>0&&h.indexOf('data-key="y"')<0,h);
 ENTRIES=[{key:'a:8-bbbbbb',id:'8-bbbbbb',kind:'ask',cat:'change',title:'run',waiting:false,running:true,console:false,review:false,choices:[],body:['line 1'],out:[]}];
 await con();h=await con();
 check('a running one shows its output and can be stopped',h.indexOf('line 1')>0&&/data-key="stop"/.test(h),h);
 ENTRIES=[{key:'a:7-cccccc',id:'7-cccccc',kind:'ask',cat:'change',title:'review',waiting:true,running:false,console:false,review:true,choices:[{key:'k',asks:false,what:'keep',recommended:false},{key:'p',asks:false,what:'push',recommended:true},{key:'r',asks:true,what:'back',recommended:false}],body:[],out:[]}];
 await con();h=await con();
 check('a review shows its choices, the recommended one marked',/class="con-btn ok"[^>]*data-key="p"/.test(h)&&/class="con-btn "[^>]*data-key="k"/.test(h)&&h.indexOf('Your choice? [k/p/r/n]')>0,h);
 typed('r 2');await settle();
 check('a choice with a number can be typed',sent('POST /api/desk/answer {"session":"worker","id":"7-cccccc","key":"r 2"}'),CALLS.slice(-3));
 PROJ.messages=[{id:'M-001',from:'worker',to:'you',body:'one',acked:false,stage:'delivered'},{id:'M-002',from:'worker',to:'other',body:'two',acked:false,stage:'sent'},{id:'M-003',from:'other',to:'worker',body:'re M-002 ok',acked:true,stage:'accepted'}];
 POLL();await settle();click('wait-open',{'data-sess':'worker'});await settle();
 h=(EL.dIn.innerHTML.match(/<b>M-00\d<\/b>.*?<span class="m-st">[^<]*/g)||[]).map(function(x){return x.slice(3,8)+' '+x.split('>').pop();}).sort().join(', ');
 check('each message says how far it got',h==='M-001 delivered, M-002 replied, M-003 accepted',h||EL.dIn.innerHTML);
 PROJ.waiting=[{id:'6-dddddd',session:'worker',command:'x',is_script:true,created_ms:1}];POLL();await settle();
 click('wait-deny',{'data-id':'6-dddddd','data-ws':'/w/two'});await settle();
 check('the waiting box answers the same way',sent('POST /api/desk/answer {"session":"worker","id":"6-dddddd","key":"n"}')&&EL.wait.innerHTML.indexOf('denied: cancelled')>0,EL.wait.innerHTML);
 PROJ.groups=[{name:'web',topic:'the <page>',members:[{session:'worker',ws:'/w/two',folder:'two'},{session:'api',ws:'/w/two.lead',folder:'two.lead'}],rep:{session:'api',ws:'/w/two.lead'}}];
 click('go',{'data-view':'sessions'});POLL();await settle();h=EL.groupBar.innerHTML;
 check('a group shows its topic, escaped, and its members, one marked as the representative',h.indexOf('the &lt;page&gt;')>0&&h.indexOf('data-s="worker"')>0&&(h.match(/&middot; representative/g)||[]).length===1&&h.indexOf('two.lead</span>')>0,h);
 check('a chat that is in it is not offered again',h.indexOf('<option value="worker"')<0,h);
 click('grp-pin',{'data-on':'0','data-g':'web','data-s':'worker','data-f':'two'});await settle();
 check('its name makes a member the representative',sent('POST /api/groups {"action":"pin","group":"web","session":"worker","folder":"two"}'),CALLS.slice(-3));
 click('grp-remove',{'data-g':'web','data-s':'api','data-f':'two.lead'});await settle();
 check('its x removes a member of another folder',sent('POST /api/groups {"action":"remove","group":"web","session":"api","folder":"two.lead"}'),CALLS.slice(-3));
 PROJ.groups=[];POLL();await settle();
 check('with no groups nothing is drawn',EL.groupBar.innerHTML==='',EL.groupBar.innerHTML);
}
async function contextSteps(){
 var h,n;function sent(line){return CALLS.indexOf(line)>=0;}
 PROJ.sessions=[CHAT];click('go',{'data-view':'sessions'});POLL();await settle();
 click('ctx-back',{'data-sess':'worker'});await settle();
 check('a chat has a Context button',EL.dIn.innerHTML.indexOf('data-act="ctx-open" data-sess="worker"')>0,EL.dIn.innerHTML);
 click('ctx-open',{'data-sess':'worker'});check('its context opens at once',EL.dIn.innerHTML.indexOf('Looking...')>0,EL.dIn.innerHTML);await settle();h=EL.dIn.innerHTML;
 check('it shows the size, the pieces by kind, escaped, and what changed since',h.indexOf('About 1,200 tokens')>0&&h.indexOf('since the compaction')>0&&h.indexOf('/src/&lt;a&gt;.rs')>0&&h.indexOf('<em>file changed since</em>')>0&&h.indexOf('data-piece="S-9.2"')>0,h);
 check('and offers the context before the compaction',h.indexOf('<option value="2">The one before')>0,h);
 n=CALLS.length;POLL();await settle();check('a poll does not close what is open in it',EL.dIn.innerHTML===h&&CALLS.length===n+1,CALLS.slice(n));
 var box=mk('d'),pre=mk('pre');box.open=true;box.getAttribute=function(k){return k==='data-piece'?'S-9.2':null;};box.querySelector=function(){return pre;};
 HANDLERS.toggle.forEach(function(f){f({target:box});});await settle();
 check('a piece opened there fetches its text',pre.textContent==='fn <main>()'&&sent('POST /api/context {"session":"worker","piece":"S-9.2"}'),CALLS.slice(-2));
 var pick=mk('ctxWin');pick.value='2';pick.hasAttribute=function(){return false;};HANDLERS.change.forEach(function(f){f({target:pick});});await settle();h=EL.dIn.innerHTML;
 check('another context can be chosen',sent('POST /api/context {"session":"worker","window":2}')&&h.indexOf('S-1 to S-7')>0&&h.indexOf('Older runs')>0,h);
 click('ctx-back',{'data-sess':'worker'});await settle();check('and back leads to the chat',EL.dIn.innerHTML.indexOf('data-act="node-con"')>0,EL.dIn.innerHTML.slice(0,300));
 click('drawer-close');PROJ.sessions=[];POLL();await settle();
}
steps().catch(function(e){check('the page script runs',false,e&&e.stack||e);}).then(function(){if(typeof console!=='undefined')console.log(OUT.join('\n'));});
