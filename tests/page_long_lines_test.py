# /llm_harness/tests/page_long_lines_test.py
"""Cut-off lines on the web page scroll by themselves (owner, 2026-12-23; spec: docs/backlog.md, rules from the leader's brief).
Reads ui.html like the other page tests: one shared marquee for every view, its reduced-motion rule, no library, a frame that
reads no layout, a running copy that never widens its line. With Node (or the engine named in WEB_PAGE_JS) it also runs the
page's own marquee block on a small stand-in DOM and checks what the owner asked for: pause, speed, loop, lines that stay
still, quiet while typing, selecting or dragging, a rebuilt card going on where it was."""
import os
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
PAGE = os.path.join(HERE, "..", "rust", "crates", "harness-desk", "src", "ui.html")
FAILS = []


def check(ok, name):
    print(("PASS " if ok else "FAIL ") + name)
    if not ok:
        FAILS.append(name)


def rule_at(css, sel):
    at = css.find(sel)
    return css[at:css.find("}", at) + 1] if at >= 0 else ""


def static_checks(page):
    check(page.count("function marquee(") == 1, "one marquee function on the page")
    check(page.count("marquee();") == 1, "one start call, no call per view")
    a, b = page.find("// marquee: begin"), page.find("// marquee: end")
    check(0 <= a < b, "the marquee block is marked")
    block = page[a:b]
    script = page[page.rindex("<script>"):page.rindex("</script>")]
    outside = script.replace(block, "")
    for word in ("mq-", "data-mq", "scrollLeft"):
        check(word not in outside, "no view scrolls its own lines (%s outside the shared block)" % word)
    css = page[:page.find("<script")]
    rules = [r for r in css.split("}") if "text-overflow:ellipsis" in r and ".mq" not in r]
    check(not [r for r in rules if "animation" in r or "mask-image" in r], "no cut-off line has its own animation or fade")
    rm = css.find("@media (prefers-reduced-motion: reduce){")
    rmr = css[rm:css.find("}}", rm) + 2] if rm >= 0 else ""
    check(".mq-run" in rmr and ".mq-loop::after{content:none" in rmr, "reduced motion: the stylesheet shows a still line")
    check("prefers-reduced-motion: reduce" in block and "rm.matches" in block, "reduced motion: the function stops too")
    check("<script src" not in page and "import " not in script and "require(" not in script, "no library is added")
    t = block.find("function tick(")
    tick = block[t:block.find("\n  }\n", t)]
    reads = [w for w in ("scrollWidth", "clientWidth", "offsetWidth", "getBoundingClientRect", "getComputedStyle", "offsetLeft") if w in tick]
    check(t >= 0 and not reads, "a frame reads no layout, so dragging stays smooth %s" % reads)
    obs = block[block.find(".observe(document.body"):]
    check("attributes" not in obs[:obs.find(")")], "the page watch ignores attribute writes (no rescan per frame)")
    copy = rule_at(css, ".mq-loop::after{")
    check("position:absolute" in copy, "the running copy never adds to the line's size (session tree layout kept)")
    check(".style." not in block, "the marquee writes no inline style on a line")
    for s in ("pre", "input", "textarea", "select", "[contenteditable]", "[data-no-marquee]", ".n-con"):
        check(s in block[block.find("SKIP="):block.find(";", block.find("SKIP="))], "skip list holds %s" % s)
    for ev in ("keydown", "pointerdown", "selectionchange", "document.hidden", "IntersectionObserver"):
        check(ev in block, "the marquee watches %s" % ev)
    return block


JS = r"""
var OUT=[];function ok(c,n){OUT.push((c?'PASS ':'FAIL ')+n);}
var T=0,RAF=[],IV=[],WL={},DL={},SEL=null,RM={matches:false},READS=0;
function setG(k,v){Object.defineProperty(globalThis,k,{value:v,writable:true,configurable:true});}
var BASE={whiteSpace:'nowrap',textOverflow:'ellipsis',overflowX:'hidden',display:'block',webkitLineClamp:'none',backgroundColor:'rgba(0, 0, 0, 0)',borderLeftWidth:'0px',borderRightWidth:'0px',borderTopWidth:'0px',borderBottomWidth:'0px',paddingLeft:'0px',paddingRight:'0px',position:'static'};
var BOX={whiteSpace:'normal',textOverflow:'clip',overflowX:'visible'};
function El(tag,o){o=o||{};var self=this;this.tagName=tag.toUpperCase();this.children=o.kids||[];this.parentElement=null;this.textContent=o.text||'';
 this.attrs=Object.assign({},o.attrs||{});this.sw=o.sw||0;this.cw=o.cw||0;this.cs=Object.assign({},BASE,o.cs||{});this.after=o.after||'none';
 this.scrollLeft=0;this.isConnected=true;this.isContentEditable=false;this.children.forEach(function(k){k.parentElement=self;});
 var cl=new Set((o.cls||'').split(/\s+/).filter(Boolean));this.className=Array.from(cl).join(' ');
 function sync(){self.className=Array.from(cl).join(' ');}
 this.classList={add:function(){for(var i=0;i<arguments.length;i++)cl.add(arguments[i]);sync();},remove:function(){for(var i=0;i<arguments.length;i++)cl.delete(arguments[i]);sync();},
  toggle:function(c,on){if(on===undefined)on=!cl.has(c);if(on)cl.add(c);else cl.delete(c);sync();return on;},contains:function(c){return cl.has(c);}};}
Object.defineProperty(El.prototype,'scrollWidth',{get:function(){READS++;return this.sw;}});
Object.defineProperty(El.prototype,'clientWidth',{get:function(){READS++;return this.cw;}});
El.prototype.nodeType=1;
El.prototype.is=function(s){s=s.trim();if(s[0]==='.')return this.classList.contains(s.slice(1));if(s[0]==='[')return s.slice(1,-1) in this.attrs;return this.tagName===s.toUpperCase();};
El.prototype.closest=function(sel){var ps=sel.split(','),e=this;while(e){for(var i=0;i<ps.length;i++)if(e.is(ps[i]))return e;e=e.parentElement;}return null;};
El.prototype.getAttribute=function(k){return k in this.attrs?this.attrs[k]:null;};
El.prototype.setAttribute=function(k,v){this.attrs[k]=String(v);};
El.prototype.removeAttribute=function(k){delete this.attrs[k];};
El.prototype.querySelectorAll=function(){var r=[];(function w(e){e.children.forEach(function(k){r.push(k);w(k);});})(this);return r;};
function gcs(el,p){READS++;if(p==='::after')return{content:el.after};if(p)return{content:'none'};var c=Object.assign({},el.cs);c.getPropertyValue=function(k){return k==='-webkit-line-clamp'?el.cs.webkitLineClamp:'';};return c;}
function line(o){o=o||{};return new El(o.tag||'div',{text:o.text||'a long session aim that does not fit',sw:o.sw||300,cw:o.cw||100,cls:o.cls||'ln',cs:o.cs,after:o.after,attrs:o.attrs,kids:o.kids});}
function card(id,kids,o){o=o||{};return new El('div',{kids:kids,attrs:Object.assign({'data-id':id},o.attrs||{}),cls:o.cls||'card',cs:BOX});}
var BODY;
function env(nodes,reduce){
 T=1000;RAF=[];IV=[];WL={};DL={};SEL=null;RM={matches:!!reduce};READS=0;
 BODY=new El('body',{kids:nodes,cs:BOX});
 setG('document',{body:BODY,hidden:false,querySelector:function(){return null;},addEventListener:function(t,f){(DL[t]=DL[t]||[]).push(f);}});
 setG('window',{matchMedia:function(){return RM;},addEventListener:function(t,f){(WL[t]=WL[t]||[]).push(f);},getSelection:function(){return SEL;}});
 setG('requestAnimationFrame',function(f){RAF.push(f);});setG('setInterval',function(f){IV.push(f);});
 setG('MutationObserver',function(cb){this.observe=function(){};});setG('getComputedStyle',gcs);
 setG('performance',{now:function(){return T;}});Date.now=function(){return T;};setG('DRAG_ACT',null);
 load();
}
function frames(ms){var end=T+ms;while(T<end){T+=16;var q=RAF;RAF=[];q.forEach(function(f){f(T);});}}
function fire(map,t){(map[t]||[]).forEach(function(f){f({});});}
function rescan(){IV.forEach(function(f){f();});}
function load(){
BLOCK
}
// the pause, the speed and the loop
var a=line(),fits=line({text:'short',sw:100,cw:100}),near=line({text:'nearly',sw:102,cw:100});
env([card('s1',[a]),fits,near]);
frames(1700);ok(a.scrollLeft===0&&!a.classList.contains('mq-run'),'a long line first waits 1.8 s with its ellipsis');
frames(600);var x1=a.scrollLeft;ok(x1>20&&a.classList.contains('mq-run')&&a.classList.contains('mq-loop'),'then it runs left with its copy');
frames(500);var sp=(a.scrollLeft-x1)/0.5;ok(sp>110&&sp<130,'it runs at about 120 px/s ('+Math.round(sp)+')');
ok(a.getAttribute('data-mq')===a.textContent,'the copy holds the same text');
var mx=0,drop=false,prev=a.scrollLeft;for(var i=0;i<250;i++){frames(16);if(a.scrollLeft<prev)drop=true;prev=a.scrollLeft;mx=Math.max(mx,a.scrollLeft);}
ok(drop&&mx<332&&mx>300,'the loop wraps after the text and a 32px gap, never past it ('+Math.round(mx)+')');
ok(fits.scrollLeft===0&&!fits.classList.contains('mq'),'a line that fits never moves');
ok(near.scrollLeft===0&&!near.classList.contains('mq'),'a line only 2px too wide never moves');
ok(a.classList.contains('mq-rel'),'a static running line holds its copy inside it');
// quiet while typing
a=line();env([card('s1',[a])]);frames(2500);var x0=a.scrollLeft;fire(WL,'keydown');frames(1000);
ok(a.scrollLeft===x0,'nothing moves while the owner types');frames(600);ok(a.scrollLeft>x0,'it goes on from where it stood once typing stops');
// quiet while a button is held (selecting text, dragging)
a=line();env([card('s1',[a])]);frames(2500);x0=a.scrollLeft;fire(WL,'pointerdown');frames(2000);
ok(a.scrollLeft===x0,'nothing moves while a pointer button is held');fire(WL,'pointerup');frames(100);ok(a.scrollLeft>x0,'it goes on after the button is let go');
a=line();env([card('s1',[a])]);frames(2500);x0=a.scrollLeft;setG('DRAG_ACT',{});frames(1000);ok(a.scrollLeft===x0,'nothing moves while a card is dragged');
// a selected line stays
a=line();var b=line({text:'another long line that does not fit'});env([card('s1',[a]),card('s2',[b])]);frames(2500);x0=a.scrollLeft;var y0=b.scrollLeft;
SEL={isCollapsed:false,rangeCount:1,containsNode:function(e){return e===a;}};fire(DL,'selectionchange');frames(1000);
ok(a.scrollLeft===x0,'a line with selected text stays still');ok(b.scrollLeft!==y0,'a line without selection goes on');
// hidden tab, reduced motion
a=line();env([card('s1',[a])]);frames(2500);x0=a.scrollLeft;document.hidden=true;frames(1000);ok(a.scrollLeft===x0,'nothing moves while the tab is hidden');
a=line();env([card('s1',[a])],true);frames(4000);ok(a.scrollLeft===0&&!a.classList.contains('mq-run'),'reduced motion: nothing moves');
// what stays still
var kids={
 'pre':new El('pre',{text:'x'.repeat(80),sw:300,cw:100,cs:BASE}),
 'input':line({tag:'input'}),'textarea':line({tag:'textarea'}),'select':line({tag:'select'}),
 'contenteditable':line({attrs:{contenteditable:'true'}}),
 'data-no-marquee':card('q',[line()],{attrs:{'data-no-marquee':''}}),
 'the console output':card('c',[line()],{cls:'n-con'}),
 'line-clamp':line({cs:{webkitLineClamp:'2'}}),
 'wrapping text':line({cs:{whiteSpace:'normal'}}),
 'a flex box':line({cs:{display:'flex'}}),
 'a box with an icon':line({kids:[new El('i',{cs:BOX})]})};
var all=[];for(var k in kids)all.push(kids[k]);env(all);frames(3000);
for(var k in kids){var e=kids[k],moved=false;[e].concat(e.querySelectorAll()).forEach(function(n){if(n.scrollLeft||n.classList.contains('mq'))moved=true;});ok(!moved,'stays still: '+k);}
// own background, own ::after
a=line({cs:{backgroundColor:'rgb(240, 240, 240)'}});env([card('s1',[a])]);frames(2500);ok(a.classList.contains('mq-nofade')&&a.scrollLeft>0,'a line with its own background runs without the fade');
a=line({after:'"!"'});env([card('s1',[a])]);frames(3780);ok(Math.abs(a.scrollLeft-200)<1&&!a.getAttribute('data-mq'),'a line with its own ::after runs to its end, with no copy');
frames(850);ok(a.scrollLeft===0,'then waits 1.1 s and jumps back');
// text change, rebuilt card, a box made wider
a=line();env([card('s1',[a])]);frames(2500);a.textContent='a new text for this line, also too long';rescan();frames(16);
ok(a.scrollLeft===0,'a changed text goes back to the pause');frames(1000);ok(a.scrollLeft===0,'and waits there again');
a=line();env([card('s1',[a])]);frames(2500);x0=a.scrollLeft;a.isConnected=false;var a2=line();BODY.children=[card('s1',[a2])];BODY.children[0].parentElement=BODY;rescan();frames(16);
ok(a2.scrollLeft>=x0,'a card rebuilt by a poll goes on where its line was');
a=line();env([card('s1',[a])]);frames(2500);a.cw=400;rescan();frames(50);ok(a.scrollLeft===0&&!a.classList.contains('mq'),'a line whose box grew to fit stops');
// a few hundred lines: frames read no layout
var many=[];for(var i=0;i<300;i++)many.push(card('n'+i,[line({text:'long line number '+i}),line({text:'fit '+i,sw:80,cw:100})]));
env(many);READS=0;frames(3000);ok(READS===0,'300 running lines: no frame reads layout');
var moving=0;many.forEach(function(c){if(c.children[0].scrollLeft>0)moving++;});ok(moving===300,'all 300 long lines run ('+moving+')');
console.log(OUT.join('\n'));
"""


def behaviour(block):
    engine = os.environ.get("WEB_PAGE_JS") or shutil.which("node")
    if not engine:
        print("SKIP the behaviour run needs node, or WEB_PAGE_JS")
        return
    path = os.path.join(tempfile.mkdtemp(prefix="page-lines-"), "lines.js")
    with open(path, "w", encoding="utf-8") as f:
        f.write(JS.replace("\nBLOCK\n", "\n" + block + "\n"))
    r = subprocess.run([engine, path], capture_output=True, text=True, encoding="utf-8", timeout=60)
    out = (r.stdout + r.stderr).strip()
    print(out)
    passed = sum(1 for l in out.splitlines() if l.startswith("PASS "))
    for l in out.splitlines():
        if l.startswith("FAIL "):
            FAILS.append(l[5:])
    if r.returncode != 0 or passed < 30:
        FAILS.append("the behaviour run: exit %s, %d checks passed" % (r.returncode, passed))


def main():
    with open(PAGE, encoding="utf-8") as f:
        page = f.read()
    block = static_checks(page)
    behaviour(block)
    if FAILS:
        print("FAIL %d check(s)" % len(FAILS))
        return 1
    print("OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
