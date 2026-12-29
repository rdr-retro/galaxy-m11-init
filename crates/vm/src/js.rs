//! Classic inline scripts are parsed before any code is evaluated.
#[path = "js_runtime.rs"]
mod runtime;
#[path = "js_syntax.rs"]
mod syntax;
use super::{Element, Node};

pub(super) fn collect(node: &Node, scripts: &mut Vec<(usize, String)>, budget: &mut usize, total: &mut usize) {
    let Node::Element(el) = node else { return };
    if matches!(el.tag.as_str(), "template" | "noscript") {
        return;
    }
    if el.tag == "script"
        && el.attr("src").is_none()
        && matches!(
            el.attr("type")
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
                .as_str(),
            "" | "text/javascript" | "application/javascript"
        )
    {
        if let [Node::Text(src)] = &el.children[..] {
            *total += 1;
            if scripts.len() < 96 && src.len() <= 4_194_304 && src.len() <= *budget {
                *budget -= src.len();
                scripts.push((*total, src.clone()));
            }
        }
    }
    for child in &el.children {
        collect(child, scripts, budget, total);
    }
}

fn find<'a>(node: &'a mut Node, id: &str) -> Option<&'a mut Element> {
    let Node::Element(el) = node else { return None };
    if el.handle.as_deref() == Some(id)
        || id.strip_prefix("\0tag:") == Some(&el.tag)
        || (!id.starts_with('\0') && el.attr("id") == Some(id))
    {
        return Some(el);
    }
    el.children.iter_mut().find_map(|child| find(child, id))
}

// Bind wrappers to a specific element. HTML IDs are mutable and may be absent
// or duplicated, while handles survive the renderer's transactional DOM clones.
fn assign_handles(node: &mut Node, next: &mut usize) {
    if let Node::Element(el) = node {
        if el.handle.is_none() {
            el.handle = Some(format!("\0parsed:{}", *next));
            *next += 1;
        }
        for child in &mut el.children {
            assign_handles(child, next);
        }
    }
}

enum Query<'a> {
    Id(&'a str),
    Tag(&'a str),
    Name(&'a str),
    Classes(Vec<&'a str>),
    Css(Vec<Vec<String>>),
}

impl Query<'_> {
    fn accepts(&self, path: &[&Element], el: &Element) -> bool {
        match self {
            Self::Id(id) => !id.is_empty() && el.attr("id") == Some(*id),
            Self::Tag(tag) => *tag == "*" || el.tag.eq_ignore_ascii_case(tag),
            Self::Name(name) => el.attr("name") == Some(*name),
            Self::Classes(list) => !list.is_empty() && list.iter().all(|c| el.class(c)),
            Self::Css(selectors) => selectors
                .iter()
                .any(|parts| super::css_selectors::matches(path, parts)),
        }
    }
    fn visit<'a>(
        &self,
        node: &'a Node,
        path: &mut Vec<&'a Element>,
        single: bool,
        out: &mut Vec<String>,
        budget: &mut usize,
    ) -> Result<(), &'static str> {
        let Node::Element(el) = node else {
            return Ok(());
        };
        let cost = match self {
            Self::Css(list) => list.len(),
            _ => 1,
        };
        *budget = budget.checked_sub(cost).ok_or("step budget")?;
        path.push(el);
        if el.tag != "#document" && self.accepts(path, el) {
            if out.len() >= 8192 {
                return Err("DOM budget");
            }
            if let Some(key) = &el.handle {
                out.push(key.clone());
            }
        }
        if el.tag != "template" {
            for child in &el.children {
                if single && !out.is_empty() {
                    break;
                }
                self.visit(child, path, single, out, budget)?;
            }
        }
        path.pop();
        Ok(())
    }
}

pub(super) fn run(
    root: &mut Node,
    title: &mut String,
    log: &mut Vec<String>,
    base: &str,
    effects: &mut super::ScriptEffects,
    viewport: (f32, f32),
) -> (usize, usize) {
    let mut scripts = Vec::new();
    let (mut total, mut budget) = (0, 8_388_608);
    collect(root, &mut scripts, &mut budget, &mut total);
    if scripts.is_empty() {
        return (0, total);
    }
    assign_handles(root, &mut 0);
    // The host may enter through a small Android VM or GUI thread stack.
    // Keep recursive parsing and evaluation off that stack.
    let completed = std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("asteroid-js".into())
            .stack_size(16 * 1024 * 1024)
            .spawn_scoped(scope, || {
                runtime::execute(root, title, scripts, log, base, effects, viewport)
            })
            .ok()
            .and_then(|worker| worker.join().ok())
    })
    .unwrap_or_else(|| {
        log.push("JS worker failed".into());
        0
    });
    (completed, total)
}

#[test]
fn arithmetic_and_selector() {
    let html = r#"<b id="total"></b><script>
    /* subtotal */ let n = 3 + 2 * 4; n = (n - 1) / 2;
    window.document.querySelector('#total').innerText = 'Total ' + n;
    document.title = 'IVA ' + (n * 0.2);</script>"#;
    let page = super::render_with_scripts(html, "", 1., true);
    assert_eq!(page.text, "Total 5");
    assert_eq!(page.title, "IVA 1");
    let html = "<script>const a = 1; a = 2; document.title = a;</script>";
    assert!(super::render_with_scripts(html, "", 1., true)
        .title
        .is_empty());
}

#[test]
fn deferred_functions_and_budget() {
    let html = r#"<p id=x>old</p><script>
    function sum(x,y) {return x+y;}
    function twice(x) {return sum(x,x);}
    let n=1;
    document.addEventListener('DOMContentLoaded', () => {
        document.querySelector('#x').textContent = 'Value } ' + twice(n);
    });
    document.addEventListener("DOMContentLoaded", function(){document.title='ready';});
    n=21;
    </script>"#;
    let page = super::render_with_scripts(html, "", 1., true);
    assert_eq!(page.title, "ready");
    assert_eq!(page.text, "Value } 42");
    let recursive = "<script>function f(x){return f(x);} document.title=f(2);</script>";
    assert!(super::render_with_scripts(recursive, "", 1., true)
        .title
        .is_empty());
}

#[test]
fn script_budget_counts_skipped_programs() {
    let source = format!(
        "<script>/*{}*/document.title='large';</script>",
        "a".repeat(600000)
    );
    let page = super::render_with_scripts(&source.repeat(16), "", 1., true);
    assert_eq!(page.title, "large");
    assert_eq!(page.scripts, (13, 16));
}

#[test]
fn shared_window_and_objects() {
    let source = r#"<script>
      window.app=window.app||{};
      window.app.settings=window.app.settings||{count:4};
      const alias=window.app.settings;
      alias.count=alias.count+1;
    </script><script>window.app.settings.count=99; throw 1;</script>
    <script>document.title='Items '+window.app.settings.count;</script>"#;
    let page = super::render_with_scripts(source, "", 1., true);
    assert_eq!(page.title, "Items 5");
    assert_eq!(page.scripts, (2, 3));
}

#[test]
fn execution_requires_a_valid_dom_target() {
    let html="<script>document.getElementById('missing').textContent='x';</script><script>document.title='continued'</script>";
    let p = super::render_with_scripts(html, "", 1., true);
    assert_eq!(p.scripts, (1, 2));
    assert_eq!(p.title, "continued");
    assert!(p.script_log[0].contains("invalid property assignment"));
}

#[test]
fn nested_functions_and_lazy_calls() {
    let source = r#"<script>
    (function(){ var enabled=false;
      (function(){enabled && missing('not called'); this.answer = 7;}).call(this);
    })();
    </script><script>
    function counter(n){return function(x){n+=x;return n}}
    const plus=counter(window.answer);
    document.title=plus(5)+':'+plus(3);
    </script>"#;
    let page = super::render_with_scripts(source, "", 1., true);
    assert_eq!(page.scripts, (2, 2), "{:?}", page.script_log);
    assert_eq!(page.title, "12:15");
}
#[test]
fn timers_run_after_scripts_in_due_order() {
    let source = r#"<p id=test style="display:none">shown</p><script>
        (function(){const id="test";
            setTimeout(function(){document.getElementById(id).setAttribute("style","");document.title+='b';},2E3);
            setTimeout(()=>{document.title+='a'},100);
        })();
    </script><script>document.title='first:';</script>"#;
    let page = super::render_with_scripts(source, "", 1., true);
    assert_eq!(page.scripts, (2, 2), "{:?}", page.script_log);
    assert_eq!(page.title, "first:ab");
    assert_eq!(page.text, "shown");
}
#[test]
fn arrays_loops_and_exceptions() {
    let source = r#"<script>
    var a=[]; for (let i=0;i<5;i++) {if(i===2) continue; a.push(i*2);}
    try {throw 'value'} catch(e) { document.title=e+':'+a.join('-'); }
    </script>"#;
    let page = super::render_with_scripts(source, "", 1., true);
    assert_eq!(page.title, "value:0-2-6-8", "{:?}", page.script_log);
}

#[test]
fn constructors_and_dynamic_scope() {
    let source = r#"<script>
    function Point(x){this.x=x}
    Point.prototype.distance=function(){return this.x*2};
    let p=new Point(4);
    var n=1;
    function scope(){let n=3;return eval('n')+(0,eval)('n')}
    document.title=(p instanceof Point)+':'+p.distance()+':'+scope();
    </script><script>eval('while(true){}')</script>"#;
    let page = super::render_with_scripts(source, "", 1., true);
    assert_eq!(page.title, "true:8:4", "{:?}", page.script_log);
    assert_eq!(page.scripts, (1, 2));
    assert!(page.script_log.iter().any(|x| x.contains("step budget")));
}

#[test]
fn sparse_arrays_and_random_range() {
    let source =
        "<script>let n=Math.random(); if(n>=0 && n<1) document.title=Array(4).join('x');</script>";
    assert_eq!(
        super::render_with_scripts(source, "", 1., true).title,
        "xxx"
    );
}

#[test]
fn prototype_methods_bind_and_collections() {
    let source = r#"<script>
    var words=['z','a'].concat(['b']);words.shift();words.splice(1,0,'x');
    var results=[];var add=results.push.bind(results);
    words.forEach(function(word){add(word.toUpperCase())});
    var sym=Symbol('key');var record={};record[sym]=results.join(',');
    if(Object.prototype.hasOwnProperty.call(record,sym)){
        document.title=record[sym]+String.fromCharCode(33)+'word'.substring(3,1)
    }
    </script>"#;
    let page = super::render_with_scripts(source, "", 1., true);
    assert_eq!(page.title, "A,X,B!or", "{:?}", page.script_log);
}
#[test]
fn standard_error_and_clocks() {
    let source = r#"<script>var err=new TypeError('bad');
    if(err instanceof Error && Date.now()>0 && performance.now()>=0) document.title=err.name+err.message;
    </script>"#;
    let page = super::render_with_scripts(source, "", 1., true);
    assert_eq!(page.title, "TypeErrorbad", "{:?}", page.script_log);
}

#[test]
fn binary_data_and_typed_exceptions() {
    let source = r#"<script>
    try {null.prop;} catch(e) {if(e instanceof TypeError) document.title=atob('SG9sYQ==')}
    try {atob('?')} catch(e) { document.title+='!'+btoa('ab') }
    </script>"#;
    let page = super::render_with_scripts(source, "", 1., true);
    assert_eq!(page.title, "Hola!YWI=", "{:?}", page.script_log);
}

#[test]
fn object_descriptors_coercion_and_dates() {
    let source = r#"<script>
    let o=Object.create(null,{v:{value:3,writable:true},
      n:{get:function(){return this.v*2},set:function(x){this.v=x/2}}});
    const key={toString:function(){return 'n'}};
    o[key]=12;
    let d=new Date(0);d.setSeconds(62);
    document.title=o.n+':'+d.getSeconds()+':'+new Date(0).toISOString();
    </script>"#;
    let p = super::render_with_scripts(source, "", 1., true);
    assert_eq!(
        p.title, "12:2:1970-01-01T00:00:00.000Z",
        "{:?}",
        p.script_log
    );
}

#[test]
fn navigation_is_same_origin_and_separate_from_rendering() {
    let html="<script>document.cookie='lang=es; Path=/';document.title=document.cookie;location.replace(location.pathname+'?next')</script>";
    let p = super::render_with_scripts(html, "https://example.org/start?first", 1., true);
    assert_eq!(p.title, "lang=es");
    assert_eq!(
        p.effects.navigation.as_deref(),
        Some("https://example.org/start?next")
    );
    for dest in [
        "//other.example/path",
        "https://example.org@other.com/",
        "javascript:alert(1)",
        "https://example.org.evil/",
    ] {
        let html = format!("<script>location.href='{dest}'</script>");
        assert!(
            super::render_with_scripts(&html, "https://example.org/", 1., true)
                .effects
                .navigation
                .is_none()
        );
    }
}

#[test]
fn patterns_and_activation_lifetimes() {
    let source = r#"<script>
    function capture(x){return ()=>x}
    function args(){return arguments}
    let saved=args(7);let f=capture(2);
    function temp(x){return x+1}
    for(let i=0;i<80;i++)temp(i);
    const re=new RegExp('([a-z]+)-([0-9]+)','ig');
    document.title='Ab-7 cd-2'.replace(re,'$2:$1')+'/'+saved[0]+'/'+f();
    </script>"#;
    let p = super::render_with_scripts(source, "", 1., true);
    assert_eq!(p.title, "7:Ab 2:cd/7/2", "{:?}", p.script_log);
}
#[test]
fn sparse_length_and_pop() {
    let source="<script>let a=Array(20000);a.push('end');let tail=a.pop();a[101]=3;a.length=1;document.title=tail+':'+a[101];</script>";
    assert_eq!(
        super::render_with_scripts(source, "", 1., true).title,
        "end:undefined"
    );
}

#[test]
fn syntax_errors_in_eval_are_catchable() {
    let source = "<script>try {eval('2+')} catch(e) { document.title=e.name; }</script>";
    assert_eq!(
        super::render_with_scripts(source, "", 1., true).title,
        "SyntaxError"
    );
}

#[test]
fn sparse_methods_preserve_indices() {
    let html="<script>let a=Array(40000);a[39999]=6;let b=a.map(x=>x+1);document.title=b.length+':'+b.slice(-1).pop();</script>";
    assert_eq!(
        super::render_with_scripts(html, "", 1., true).title,
        "40000:7"
    );
}

#[test]
fn recycled_frames_preserve_escaped_objects() {
    let html = r#"<script>
    function fill(){
        let saved={v:2};
        for(let i=0;i<2200;i++){let tmp={a:i};}
        setTimeout(()=>{document.title+=saved.v},1);
        return {key:3};
    }
    document.title=fill().key+':';
    </script><script>setTimeout(()=>{document.title+='X'},2)</script>"#;
    let page = super::render_with_scripts(html, "", 1., true);
    assert_eq!(page.title, "3:2X", "{:?}", page.script_log);
}

#[test]
fn dynamic_links_render_in_webview() {
    let source = r#"<body><script>
    const a=document.createElement('a');a.href='/docs';
    a.appendChild(document.createTextNode('Open docs'));
    document.body.appendChild(a);
    const tmp=document.createElement('div');tmp.textContent='placeholder';
    document.body.appendChild(tmp);document.body.removeChild(tmp);
    </script></body>"#;
    let p = super::render_with_scripts(source, "https://example.org/", 1., true);
    assert_eq!(p.text, "Open docs", "{:?}", p.script_log);
    assert_eq!(p.links[0].2, "https://example.org/docs");
}

#[test]
fn conditional_chains_preserve_side_effects_and_type_conversions() {
    let source = r#"<script>
    let n=3;
    function change(){n=4;return false}
    const a=n===1?'a':n===2?'b':change()?'c':n===4?'d':'e';
    const b=n===3?missing:n>=4?'yes':missing;
    n='4';
    const c=n===4?'strict':n==4?'loose':'none';
    document.title=a+'/'+b+'/'+c;
    </script>"#;
    let page = super::render_with_scripts(source, "", 1., true);
    assert_eq!(page.title, "d/yes/loose", "{:?}", page.script_log);
}

#[test]
fn immediate_operands_resolve_local_names_and_lazy_arguments_in_order() {
    let source = r#"<script>
    let x=9;
    function add(a,b,c){return a+b+c}
    function calc(x){return (x++, x*=2, add(x,arguments.length,x++))}
    document.title=calc(1,2)+'/'+x;
    </script>"#;
    let page = super::render_with_scripts(source, "", 1., true);
    assert_eq!(page.title, "10/9", "{:?}", page.script_log);
}

#[test]
fn bitwise_casts_truncate_then_wrap_and_handle_nonfinite_values() {
    let source = r#"<script>
    const numbers=[-3.9|0,4294967295|0,4294967298|0,1e30|0,1/0|0,0/0|0];
    document.title=numbers.join('/');
    </script>"#;
    let page = super::render_with_scripts(source, "", 1., true);
    assert_eq!(page.title, "-3/-1/2/0/0/0", "{:?}", page.script_log);
}

#[test]
fn document_events_have_receivers_and_observe_the_lifecycle() {
    let source = r#"<script>
    document.title=document.readyState;
    const listen=function(e){
        if(this===document && e.target===document && e.currentTarget===this)
            document.title+='/'+e.type+'/'+document.readyState;
    };
    document.addEventListener('DOMContentLoaded',listen);
    document.addEventListener('DOMContentLoaded',listen);
    window.addEventListener('DOMContentLoaded',()=>document.title+='/bubble');
    window.addEventListener('load',listen);
    window.removeEventListener('load',listen);
    window.onload=()=>document.title+='old';
    window.onload=function(e){
        document.title+='/'+e.type+'/'+document.readyState;
        document.addEventListener('DOMContentLoaded',listen);
    };
    setTimeout(()=>document.title+='/timer',0);
    </script>"#;
    let page = super::render_with_scripts(source, "", 1., true);
    assert_eq!(
        page.title, "loading/DOMContentLoaded/interactive/bubble/load/complete/timer",
        "{:?}",
        page.script_log
    );
}

#[test]
fn cancelling_a_timer_does_not_cancel_later_callbacks() {
    let source = r#"<script>
    const first=setTimeout(()=>document.title+='first',0);
    setTimeout(()=>document.title+='second',1);
    clearTimeout(first);
    const third=setTimeout(()=>document.title+='third',2);
    clearTimeout(third);
    clearTimeout(first);
    </script>"#;
    let page = super::render_with_scripts(source, "", 1., true);
    assert_eq!(page.title, "second", "{:?}", page.script_log);
}

#[test]
fn location_component_changes_and_missing_dom_targets() {
    let source = r#"<script>
    window.addEventListener('load', function(){
        if(document.getElementById('unknown')===null && !document.querySelector('#absent'))
            location.search='q='+encodeURIComponent('caf\u00e9 /?&')+'&tag=#one';
    });
    </script>"#;
    let base = "https://example.org/doc?old#top";
    let p = super::render_with_scripts(source, base, 1., true);
    assert_eq!(
        p.effects.navigation.as_deref(),
        Some("https://example.org/doc?q=caf%C3%A9%20%2F%3F%26&tag=%23one"),
        "{:?}",
        p.script_log
    );
    let path = "<script>document.location.pathname='new page?';</script>";
    let p = super::render_with_scripts(path, base, 1., true);
    assert_eq!(
        p.effects.navigation.as_deref(),
        Some("https://example.org/new%20page%3F?old")
    );
    let fragment = "<script>location.hash='next step';document.title=document.URL</script>";
    let p = super::render_with_scripts(fragment, base, 1., true);
    assert!(p.effects.navigation.is_none());
    assert_eq!(p.title, "https://example.org/doc?old#next%20step");
}

#[test]
fn css_queries_keep_dom_order_identity_and_distinct_nodes_without_ids() {
    let source = r#"<body><article id="box"><p class="a">one</p><p class="a" data-kind="x,y">two</p></article>
    <script>
    const nodes=document.querySelectorAll('article > p:last-child, p.a');
    const chosen=document.querySelector('article .a[data-kind="x,y"]');
    if(nodes.length===2 && nodes.item(1)===chosen && nodes.item(2)===null &&
       document.getElementById('box')===document.querySelector('#box') &&
       document.querySelector('body')===document.body && nodes[0]!==nodes[1]){
        chosen.textContent='changed';
        document.title=nodes[0].tagName+'/'+nodes[0].textContent;
    }
    </script></body>"#;
    let page = super::render_with_scripts(source, "", 1., true);
    assert_eq!(page.title, "P/one", "{:?}", page.script_log);
    assert!(page.text.contains("changed"));
}

#[test]
fn live_tag_collections_and_static_selector_snapshots_diverge_after_dom_changes() {
    let source = r#"<body><p>one</p><script>
    let tags=document.getElementsByTagName('P');
    let original=document.querySelectorAll('p');
    let p=document.createElement('p');p.className='new';p.textContent='two';
    document.body.appendChild(p);
    document.title=original.length+'/'+tags.length+'/'+(tags[1]===document.querySelector('.new'));
    </script><script>
    document.body.removeChild(tags[0]);
    document.title+='/'+tags.length+'/'+original[0].textContent;
    </script></body>"#;
    let page = super::render_with_scripts(source, "", 1., true);
    assert_eq!(page.title, "1/2/true/1/one", "{:?}", page.script_log);
}

#[test]
fn invalid_selectors_throw_and_dom_queries_do_not_commit_partial_writes() {
    let source = r#"<div id="origin">safe</div><script>
    try {document.querySelector('div, >');} catch(e) { document.title=e.name; }
    </script><script>
    let el=document.querySelector('div');el.className='edited';
    document.querySelector('.edited').textContent='discard';
    throw 1;
    </script>"#;
    let page = super::render_with_scripts(source, "", 1., true);
    assert_eq!(page.title, "SyntaxError", "{:?}", page.script_log);
    assert_eq!(page.text, "safe");
}

#[test]
fn json_parse_is_data_and_rejects_javascript_expressions() {
    let source = r#"<script>
    const data=JSON.parse('{"rows":[-1.2e2,true,null,"x\\u0020y"]}');
    document.title=data.rows[0]+'/'+data.rows[3];
    try{JSON.parse('{"x":(document.title="bad")}')}catch(e){document.title+='/'+e.name;}
    try{JSON.parse('[01]')}catch(e){document.title+='/'+e.name;}
    </script>"#;
    let page = super::render_with_scripts(source, "", 1., true);
    assert_eq!(
        page.title, "-120/x y/SyntaxError/SyntaxError",
        "{:?}",
        page.script_log
    );
}

#[test]
fn events_bubble_capture_handlers_and_click_activation() {
    let source = r#"<body><div id="outer"><button id="btn">go</button>
    <input id="check" type="checkbox"></div><script>
    let log=[];
    document.getElementById('outer').addEventListener('click',
        e=>log.push('outer:'+e.target.id+':'+e.currentTarget.id));
    document.addEventListener('click',()=>log.push('doc'));
    window.addEventListener('click',()=>log.push('win'));
    const btn=document.getElementById('btn');
    btn.onclick=()=>log.push('btn');
    btn.click();
    const check=document.getElementById('check');
    check.addEventListener('change',()=>log.push('change:'+check.checked));
    check.click();
    const ev=new KeyboardEvent('keypress',
        {bubbles:true,cancelable:true,keyCode:13,key:'Enter'});
    btn.addEventListener('keypress',e=>{
        log.push('key:'+e.keyCode+':'+e.key);e.preventDefault();
    });
    log.push('dispatch:'+btn.dispatchEvent(ev));
    const submit=document.createEvent('Event');
    submit.initEvent('submit',true,true);
    document.getElementById('outer').addEventListener('submit',
        e=>log.push('submit:'+e.bubbles));
    btn.dispatchEvent(submit);
    const stopper=e=>{log.push('stop');e.stopPropagation();};
    btn.addEventListener('mousedown',stopper);
    document.addEventListener('mousedown',()=>log.push('doc-mouse'));
    btn.dispatchEvent(new MouseEvent('mousedown',{bubbles:true}));
    btn.removeEventListener('mousedown',stopper);
    btn.dispatchEvent(new MouseEvent('mousedown',{bubbles:true}));
    btn.focus();
    log.push('focus:'+(document.activeElement===btn));
    btn.blur();
    log.push('blur:'+(document.activeElement!==btn));
    document.title=log.join('|');
    </script></body>"#;
    let page = super::render_with_scripts(source, "", 1., true);
    assert_eq!(
        page.title,
        "btn|outer:btn:outer|doc|win|outer:check:outer|doc|win|change:true|\
         key:13:Enter|dispatch:false|submit:true|stop|doc-mouse|focus:true|blur:true",
        "{:?}",
        page.script_log
    );
}

#[test]
fn iframe_srcdoc_loads_scripts_and_dispatches_lifecycle() {
    let source = r#"<body><iframe id="frame"></iframe><script>
    const frame=document.getElementById('frame');
    frame.onload=()=>{
        const doc=frame.contentDocument;
        const item=doc.querySelector('.item');
        document.title=item.textContent+'|'+item.dataset.id+'|'+
            (frame.contentWindow.marker||'none');
        item.click();
        document.title+='|'+doc.querySelector('.item').textContent;
    };
    frame.srcdoc='<body><button class="item" data-id="7">hi</button><script>'+
        'window.marker="ready";'+
        'document.addEventListener("DOMContentLoaded",()=>{'+
        'document.querySelector(".item").textContent="loaded";});'+
        'window.addEventListener("load",()=>{'+
        'document.querySelector(".item").addEventListener("click",e=>{'+
        'e.target.textContent="clicked";});});'+
        '<'+'/script></body>';
    </script></body>"#;
    let page = super::render_with_scripts(source, "", 1., true);
    assert_eq!(page.title, "loaded|7|ready|clicked", "{:?}", page.script_log);
    assert_eq!(page.scripts, (1, 1));
}

#[test]
fn inner_html_domparser_sort_stringify_and_super() {
    let source = r#"<body><ul id="list"></ul><div id="counter"></div><script>
    const list=document.getElementById('list');
    list.innerHTML='<li data-id="1">one</li><li data-id="2">two</li>';
    let log=[list.children.length,list.querySelectorAll('li').length,
        list.children[1].dataset.id];
    const parsed=new DOMParser().parseFromString(
        '<li data-id="3">three</li>','text/html');
    list.replaceChildren(...parsed.body.childNodes);
    log.push(list.children.length,list.textContent);
    document.getElementById('counter').innerHTML='<strong>2</strong> items left';
    log.push(document.getElementById('counter').textContent);
    log.push([3,1,2].sort((a,b)=>a-b).join(','));
    class A{constructor(x){this.x=x;}get(){return this.x;}}
    class B extends A{constructor(x){super(x+1);}get(){return super.get()*2;}}
    log.push(new B(2).get());
    const metric={name:'x'};
    Object.defineProperties(metric,{parent:{writable:true,value:undefined}});
    metric.parent=metric;
    log.push(JSON.stringify(metric));
    document.title=log.join('|');
    </script></body>"#;
    let page = super::render_with_scripts(source, "", 1., true);
    assert_eq!(
        page.title,
        "2|2|2|1|three|2 items left|1,2,3|6|{\"name\":\"x\"}",
        "{:?}",
        page.script_log
    );
}

#[test]
fn unicode_escaped_identifiers_match_literal_spelling() {
    let source = "<script>var o={};o.\\u0275prov=7;var \\u{61}bc=3;\
        document.title=o.\u{275}prov+':'+abc+':'+o['\\u0275prov'];</script>";
    let page = super::render_with_scripts(source, "", 1., true);
    assert_eq!(page.title, "7:3:7", "{:?}", page.script_log);
}

#[test]
fn var_hoisting_and_computed_methods() {
    let source = r#"<script>
    (function(){ document.title = 'v' + Polymer; var Polymer = 1; })();
    const sym = Symbol.dispose;
    const o = { [sym]() { return 7; }, ['a' + 'b']() { return 8; } };
    document.title += ':' + o[sym]() + ':' + o.ab() + ':' +
        Object.isFrozen(o) + ':' + Object.isExtensible(o);
    </script>"#;
    let page = super::render_with_scripts(source, "", 1., true);
    assert_eq!(page.title, "vundefined:7:8:false:true", "{:?}", page.script_log);
}

#[test]
fn async_await_pumps_timers_and_pending_then() {
    let source = r#"<script>
    let log=[];
    async function run(){
        const value=await new Promise(resolve=>setTimeout(()=>resolve(42),0));
        log.push('await:'+value);
        document.title=log.join('|');
    }
    run();
    new Promise(resolve=>setTimeout(()=>resolve(7),0)).then(v=>{
        log.push('then:'+v);
        document.title=log.join('|');
    });
    </script>"#;
    let page = super::render_with_scripts(source, "", 1., true);
    assert_eq!(page.title, "await:42|then:7", "{:?}", page.script_log);
}

#[test]
fn date_string_search_and_mediasource() {
    let html = r#"<video id=v></video><script>
      var d = new Date(Date.UTC(2026, 11, 28, 11, 0, 0));
      var parts = [d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate(),
        d.getUTCDay(), d.getTimezoneOffset(), d.getHours(),
        'abc123'.search(/[0-9]+/), isFinite(1/0), Number.isFinite(3)];
      document.title = parts.join(':');
      var ms = new MediaSource();
      document.getElementById('v').src = URL.createObjectURL(ms);
      ms.addEventListener('sourceopen', function() {
        var sb = ms.addSourceBuffer('video/mp4; codecs="avc1.640028"');
        sb.addEventListener('updateend', function() {
          ms.endOfStream();
          document.title += ':' + ms.readyState + ':' + sb.buffered.length;
        });
        sb.appendBuffer(new Uint8Array([0, 0, 0, 24, 102, 116, 121, 112]));
      });
    </script>"#;
    let page = super::render_with_scripts(html, "", 1., true);
    assert_eq!(page.scripts, (1, 1), "{:?}", page.script_log);
    // 2026-12-28 is a Monday; Madrid is CET (UTC+1) in December.
    assert_eq!(page.title, "2026:11:28:1:-60:12:3:false:true:ended:1");
    assert_eq!(page.effects.media_segments.len(), 1);
    assert_eq!(page.effects.media_segments[0].1.len(), 8);
    assert!(MediaSource_supported());
}

fn MediaSource_supported() -> bool {
    let html = "<script>document.title = MediaSource.isTypeSupported('video/mp4; codecs=\"avc1.640028\"') + ':' + MediaSource.isTypeSupported('video/mp4; codecs=\"hvc1.1\"');</script>";
    super::render_with_scripts(html, "", 1., true).title == "true:false"
}
