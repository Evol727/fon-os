"use strict";
const $=s=>document.querySelector(s);
const panel=$("#panel"), dialog=$("#dialog"), tip=$("#tooltip"), main=$("#main");
const esc=x=>String(x??"").replace(/[&<>"']/g,c=>({"&":"&amp;","<":"&lt;",">":"&gt;",'"':"&quot;","'":"&#39;"}[c]));
const wait=ms=>new Promise(resolve=>setTimeout(resolve,ms));
const bridge=window.chrome.webview, pending=new Map();
let seq=0, state, draft="", section="", matches=[], projects=[], finding=0, busy=false, timer, pollTimer, hoverTimer;
const t=(zh,en)=>state?.lang==="en"?en:zh;
const current=()=>state.models[state.selected];
const modelName=()=>current()?.model||t("ChatGPT 登录","ChatGPT login");
const modes=()=>({codex:modelName(),inspect:t("本地检查","Local checks"),isolated:t("隔离运行","Isolated")});
const label=()=>state.task?.demo?t("离线演示","Offline demo"):modes()[state.mode];
const wires={responses:"Responses",chat:"Chat Completions",messages:"Messages"};
const suffix={responses:"/responses",chat:"/chat/completions",messages:"/messages"};
function rpc(cmd,fields={}) {
 return new Promise((resolve,reject)=>{
  const id=++seq;
  pending.set(id,{resolve,reject});
  bridge.postMessage(JSON.stringify({id,cmd,...fields}));
 });
}
bridge.addEventListener("message",({data:{id,data,error}})=>{
 const p=pending.get(id); if(!p)return;
 pending.delete(id);
 if(error)p.reject(new Error(error)); else p.resolve(data);
});
function toast(message) {
 const node=$("#toast"); node.textContent=message;node.classList.add("show");
 clearTimeout(timer);timer=setTimeout(()=>node.classList.remove("show"),3500);
}
function fail(err) {
 const target=dialog.open?$("#dangerMessage"):$("#inlineError");
 if(target){target.textContent=err.message;target.hidden=false}
 else toast(err.message);
}
function button(action,text,name="",cls="secondary",extras=""){
 return `<button type="button" class="${cls}" data-act="${action}" ${extras}>${name?icon(name):""}${esc(text)}</button>`;
}
function square(action,name,text,extra=""){
 return button(action,"",name,"square",`aria-label="${esc(text)}" title="${esc(text)}" ${extra}`);
}
function line(act,name,detail,ico,on=false,value="",disabled=false) {
 return `<button type="button" class="line ${on?"chosen":""}" ${disabled?"disabled":""} data-act="${act}" data-value="${esc(value)}" title="${esc(detail||name)}">
 ${ico?`<span class="mark">${icon(ico,19)}</span>`:""}<span class="copy"><b class="ellipsis">${esc(name)}</b>${detail?`<small class="ellipsis">${esc(detail)}</small>`:""}</span>${on?icon("check",16):icon("right",14)}</button>`;
}
function background(){
 const bands=(flip,color)=>Array.from({length:20},(_,i)=>`<path transform="${flip?"translate(1200 0) scale(-1 1)":""}" d="M-10 ${83+i*10} C 158 ${140+i*3}, 218 ${340-4*i}, 570 333" stroke="${color}" opacity="${.23-i*.007}" fill="none" stroke-width=".85"/>`).join("");
 $("#art").innerHTML=`<svg viewBox="0 0 1200 320" preserveAspectRatio="none">${bands(false,"#8fc3f8")}${bands(true,"#89acf4")}</svg>`;
}
function rail() {
 const nav=(id,name)=>`<button data-act="${id}" data-tip="${esc(name)}" aria-label="${esc(name)}">${icon(id,22)}</button>`;
 $("#rail").innerHTML=nav("home",t("工作台","Studio"))+nav("folder",t("我的项目","Projects"))+nav("models",t("模型与 API","Models & API"))+
 nav("compass",t("运行方式","Run mode"))+nav("diff",t("查看改动","Changes"))+nav("lab",t("实验室","Lab"));
 $("#bottom").innerHTML=nav("settings",t("设置","Settings"));
 $("#pins").innerHTML=state.projects.slice().sort((a,b)=>+b.favorite-+a.favorite).slice(0,3).map(p=>`<button data-act="open" data-value="${esc(p.path)}" aria-label="${esc(p.label)}" data-tip="${esc(p.label)}">${esc([...p.label].slice(0,2).join("").toUpperCase())}</button>`).join("");
 const d=state.task;
 $("#location").innerHTML=`<strong>mOne</strong><span>/</span><button data-act="folder" title="${esc(d?.root||"")}"><bdi class="ellipsis">${esc(d?.label||t("工作台","Studio"))}</bdi>${icon("down",14)}</button>`;
 $("#status").innerHTML=button("safety",state.online?t("联网前确认","Ask before sending"):t("已锁定离线","Offline only"),state.online?"shield":"lock","")+button("new",t("新任务","New task"),"plus","");
 $("#foot").textContent=d?.demo?t("演示只在临时项目中运行","Demo runs in a temporary project"):t("在副本中工作，确认后才写回原项目","Changes stay in a copy until you approve them");
 setActive();
}
function setActive(){
 document.querySelectorAll("nav button").forEach(b=>{
   const active=b.dataset.act===(section||"home");
   b.classList.toggle("active",active);
   b.setAttribute("aria-pressed",String(active));
 });
}
$("aside").addEventListener("pointerover",e=>{
 const b=e.target.closest("[data-tip]"); if(!b||b.contains(e.relatedTarget))return;
 const r=b.getBoundingClientRect();
 clearTimeout(hoverTimer);
 tip.textContent=b.dataset.tip;
 tip.style.top=r.y+r.height/2+"px";
 tip.classList.add("show");
});
$("aside").addEventListener("pointerout",e=>{
 const b=e.target.closest("[data-tip]");
 if(b&&!b.contains(e.relatedTarget))hoverTimer=setTimeout(()=>tip.classList.remove("show"),55);
});
function render(){
 clearTimeout(pollTimer);
 document.documentElement.lang=t("zh-CN","en");
 rail();
 const d=state.task;
 if(!d||d.page==="Write") compose();
 else if(["Consent","Apply","Discard"].includes(d.page)) review();
 else if(d.page==="Running") running();
 else result();
}
function compose(){
 const d=state.task, local=state.mode==="inspect"||d?.demo, name=d?.label||t("自动匹配项目","Auto-match project");
 const ideas=[[t("添加新功能","Add a feature"),"spark"],[t("排查问题","Fix a bug"),"bug"],[t("优化界面","Improve the UI"),"code"]];
 main.innerHTML=`<section class="hero">${ribbon}
 <h1>${esc(d?.demo?t("试试在副本里改代码","Try editing a copy"):local?t("检查哪个项目？","Which project should we check?"):t("今天想做什么？","What would you like to build?"))}</h1>
 <p class="hero-intro">${esc(d?.demo?t("把包邮门槛从 60 元改为 50 元，不调用模型。","Change the free shipping threshold locally."):local?t("离线检查副本。可在左侧切换到 Codex。","Check a copy offline or select Codex in the sidebar."):d?t("告诉 mOne 你想在这个项目里改什么","Describe a change for this project"):t("说出你的需求，mOne 会在本机找到对应的项目","Describe a task and mOne will find the project on this computer."))}</p>
 <div class="composer">
 <textarea id="prompt" rows="2" aria-label="${t("需求","Task")}" spellcheck="false" maxlength="8000" ${d?.demo||local&&d?"readonly":""} placeholder="${esc(local?t("输入项目名称，或点击下方选择项目","Enter a project name or select a folder"):t("例如，帮我在 mOne 的首页加一个搜索按钮…","Try “Add a search button to mOne”…"))}"></textarea>
 <div class="bar">
 <button class="tool project ${d?"linked":""}" data-act="folder" title="${esc(d?.root||name)}">${icon("folder",17)}<span class="ellipsis" id="projectLabel">${esc(name)}</span>${icon("down",13)}</button>
 <button class="tool" data-act="${local||state.mode==="isolated"?"compass":"models"}" ${d?.demo?"disabled":""}>${icon("models",17)}<span class="ellipsis">${esc(label())}</span>${icon("down",13)}</button>
 <button class="send" data-act="send" aria-label="${t("下一步","Continue")}" title="${local?t("开始本地检查","Check copy"):t("核对任务","Review task")}">${icon("up",23)}</button>
 </div></div><div id="hits"></div>
 ${d?.hasReply?`<label class="row"><input id="context" type="checkbox" ${d.includeReply?"checked":""}>${t("附带上次回复","Include last reply")}</label>`:""}
 ${d?.notice?`<div class="hint break">${esc(d.notice)}</div>`:""}
 ${local?`<div class="ideas">${button("send",d?.demo?t("开始演示","Start demo"):t("开始本地检查","Run local checks"),"check","idea")}${!d?.demo&&state.online?button("compass",t("切换运行方式","Run mode"),"compass","idea"):""}</div>`:
 `<div class="ideas">${ideas.map(([text,ico],i)=>button("idea",text,ico,"idea",`data-value="${i}"`)).join("")}</div>`}
 </section>`;
 const area=$("#prompt");
 area.value=d?.demo?t("运行示例，检查满 50 元是否包邮。","Check free shipping at 50."):local&&d?d.root:draft;
 area.oninput=()=>{draft=area.value;resize();suggest()};
 area.onkeydown=e=>{if(e.key==="Enter"&&!e.shiftKey&&!e.isComposing&&e.keyCode!==229){e.preventDefault();$("#main .send").click()}};
 function resize(){area.style.height="auto";area.style.height=area.scrollHeight+"px"}
 resize();suggest();
 if(!area.readOnly)area.focus({preventScroll:true});
}
let findTimer;
function suggest(){
 const n=++finding;
 clearTimeout(findTimer);matches=[];
 if(state.task||!$("#hits"))return;
 $("#hits").innerHTML="";
 $("#projectLabel").textContent=t("自动匹配项目","Auto-match project");
 if(!draft.trim())return;
 findTimer=setTimeout(async()=>{
  try{
   const result=await rpc("find",{text:draft});
   if(n!==finding||state.task||!$("#hits"))return;
   matches=result;
   if(result[0]?.best)$("#projectLabel").textContent=result[0].label;
   $("#hits").innerHTML=`<div class="hits"><div class="cap">${t("本机项目","Local projects")}</div>${result.slice(0,3).map(p=>line("open",p.label,p.path,"folder",p.best,p.path)).join("")||line("browse",t("打开项目文件夹","Open a folder"),t("未找到匹配的项目","No match found"),"folder")}</div>`;
  }catch(err){fail(err)}
 },180);
}
async function send(){
 const text=draft.trim();
 if(!state.task){
   const found=text?await rpc("find",{text}):[];
   const hit=text?(found[0]?.best?found[0]:null):state.projects[0];
   if(!hit){await show("folder");return}
   state=await rpc("open",{path:hit.path});
   if(!text||hit.nameOnly||state.task.page!=="Write"){
     if(hit.nameOnly) draft="";
     render();return;
   }
 }
 if(state.mode==="codex"&&!state.task.demo&&!text){render();$("#prompt").focus();return}
 if(state.mode==="codex"&&current()&&!current().ready){render();editModel(state.selected);return}
 const context=$("#context")?.checked||false;
 if(!$("#prompt")||!state.task)return;
 state=await rpc("review",{prompt:text,context});
 if(state.task.page==="Running")draft="";
 render();
}
function running(){
 const d=state.task;
 const events=d.events.map((x,i)=>`<div class="row">${i===d.events.length-1?'<span class="spinner"></span>':icon("check")}${esc(x)}</div>`).join("");
 if(!$("#progress")){
  main.innerHTML=`<div class="work">${crumb(d)}<h1>${t("正在处理任务","Working on your task")}</h1><div class="timeline" id="progress"></div>${button("stop",t("停止任务","Stop task"),"stop","danger")}</div>`;
 }
 if($("#progress").innerHTML!==events)$("#progress").innerHTML=events;
 if(d.stopping)$('[data-act="stop"]').disabled=true;
 pollTimer=setTimeout(async()=>{
  try{
   const response=await rpc("poll");
   if(state.task?.page!=="Running")return;
   state=response;
   if(state.task.page==="Running")running();else render();
  }catch(err){fail(err)}
 },350);
}
function crumb(d){return `<div class="meta"><span>${t("副本","Copy")} ${esc(d.copy)}</span><bdi class="ellipsis" title="${esc(d.root)}">${esc(d.root)}</bdi></div>`}
function diff(patch){
 return `<div class="diff">${patch.split("\n").map(l=>{
   const type=l.startsWith("diff --git")?"file":l.startsWith("@@")?"chunk":l[0]==="+"?"plusline":l[0]==="-"?"minusline":"";
   return `<span class="${type}">${esc(l)}</span>`;
 }).join("")}</div>`;
}
function result(){
 const d=state.task;
 if(d.page==="Applied"){
  main.innerHTML=`<div class="work">${crumb(d)}<h1>${t("已写回项目","Applied to project")}</h1><p class="hint good">${t("副本和存档已保留，没有自动提交。","Your copy and saves are kept. Files have not been committed.")}</p><div class="actions">${button("new",t("返回首页","Home"),"home")}${d.demo?"":button("refine",t("继续工作","Continue"),"next","primary")}</div></div>`;return;
 }
 main.innerHTML=`<div class="work">${crumb(d)}
 <h1>${d.error?t("需要检查","Review needed"):d.patch?t("查看改动","Review changes"):t("任务结果","Task result")}</h1>
 ${d.notice?`<p class="hint break">${esc(d.notice)}</p>`:""}
 ${d.error?`<p class="hint bad break">${esc(d.error)}</p>`:""}
 <div class="break summary">${esc(d.summary)}</div>
 ${d.check?`<details class="group"><summary>${esc(d.finding)}${d.finding===d.check?"":" · "+esc(d.check)}</summary><pre>${esc(d.log)}</pre></details>`:""}
 ${d.patch?diff(d.patch):`<p class="sub">${d.blocked?t("无法读取完整差异","Diff unavailable"):t("副本中没有待写回的文件改动。","No file changes to apply.")}</p>`}
 <div class="actions">${d.canRestore?button("restore",t("恢复存档","Restore"),"undo","quiet"):""}
 ${d.canRefine?button("refine",t("继续修改","Refine"),"edit"):""}
 ${d.patch&&!d.blocked?button("apply",t("写回项目","Apply changes"),"check","primary"):""}</div></div>`;
}

function modal(title,body,ok,label,cancel="close"){
 dialog.innerHTML=`<div class="between"><h2>${esc(title)}</h2>${square(cancel,"close",t("关闭","Close"))}</div>${body}<p hidden id="dangerMessage" class="hint bad"></p><div class="actions">${button(cancel,t("取消","Cancel"))}${button(ok,label,"check","primary")}</div>`;
 dialog.dataset.dismiss=cancel;
 if(!dialog.open)dialog.showModal();
 dialog.scrollTop=0;
}
function review(){
 const d=state.task, consent=d.page==="Consent", apply=d.page==="Apply";
 const title=consent?t("允许本次联网？","Allow this turn online?"):apply?t("写回原项目？","Apply to the original project?"):t("恢复到本轮之前？","Restore the previous save?");
 const action=consent?t("允许本次并开始","Allow this turn"):apply?t("确认写回","Apply changes"):t("从存档恢复","Restore");
 const scope=d.endpoint?t("本机 Codex 在 mOne 沙箱外管理文件与工具。代码和命令输出可能发给下方服务，费用由服务商收取。","Local Codex manages files and tools outside mOne’s sandbox. The provider may receive code and command output. Provider fees apply."):
 state.mode==="isolated"?t("隔离模式会向 OpenAI 发送代码和命令输出。使用 FON_OPENAI_API_KEY，API 单独计费。","The sandbox can send code and tool output to OpenAI using FON_OPENAI_API_KEY. API charges apply."):
 t("本机 Codex 在 mOne 沙箱外管理文件与工具。代码和命令输出可能发给 OpenAI，使用 ChatGPT 账号额度。","Local Codex controls files and tools outside mOne’s sandbox. Code and tool output may go to OpenAI using your ChatGPT allowance.");
 let body=`<dl><dt>${t("项目","Project")}</dt><dd>${esc(d.root)}</dd><dt>${t("副本","Copy")}</dt><dd>${esc(d.copy)}</dd>`;
 if(consent){
  body+=`<dt>${t("模型","Model")}</dt><dd>${esc(d.agent)}</dd><dt>Codex</dt><dd>${esc(d.cli)}</dd>`;
  if(d.endpoint)body+=`<dt>${t("协议","Format")}</dt><dd>${esc(d.wire)}</dd><dt>API</dt><dd>${esc(d.endpoint)}</dd>`;
  body+=`</dl><p class="hint warn">${esc(scope)}</p><strong>${t("本轮发送内容","Request")}</strong><pre>${esc(d.request)}</pre>`;
 }else{
  body+=`</dl><div class="hint warn">${apply?t("写回包含此前改动的完整差异，不自动提交。","Applies the full diff, including earlier edits, without committing."):t("在新副本中恢复文件，保留当前副本。","Restores files in a new copy and keeps the current copy.")}${apply&&!d.passed?t(" 尚无通过项目测试的记录。"," No passing project test on record."):""}</div>`;
  if(apply)body+=diff(d.patch);
 }
 modal(title,body,"approve",action,"cancel");
 const approve=dialog.querySelector('[data-act="approve"]');
 const check=()=>{
  approve.disabled=dialog.scrollHeight-dialog.scrollTop-dialog.clientHeight>4;
  approve.innerHTML=approve.disabled?icon("down")+t("向下滚动核对","Scroll to review"):icon("check")+esc(action);
 };
 dialog.onscroll=check;
 check();
}
dialog.addEventListener("cancel",e=>{e.preventDefault();dialog.querySelector(`[data-act="${dialog.dataset.dismiss}"]`)?.click()});
dialog.addEventListener("close",()=>{dialog.onscroll=null});
let lookupToken=0, lookupRunning=false, editIndex=null, duplicate=false, wire="responses", deleteIndex;
function cancelLookup(){
 ++lookupToken;
 if(lookupRunning)rpc("lookupCancel").catch(()=>{});
 lookupRunning=false;
}
function hide(){
 cancelLookup();
 panel.hidden=true;panel.replaceChildren();$("#shade").hidden=true;section="";setActive();
}
function drawer(id,title,content,wide=false){
 cancelLookup();
 section=id;setActive();tip.classList.remove("show");
 $("#shade").hidden=false;
 panel.classList.toggle("wide",wide);
 panel.innerHTML=`<div class="between"><h2>${esc(title)}</h2>${square("hide","close",t("关闭","Close"))}</div><div class="panelbody">${content}<div hidden class="hint bad break" id="inlineError"></div></div>`;
 panel.hidden=false;panel.scrollTop=0;
}
function projectRows(list){
 const items=list.map(p=>{
   const known=state.projects.find(x=>x.path===p.path);
   return `<div class="pair">${line("open",p.label,p.path,"folder",state.task?.root===p.path,p.path)}${known?square("favorite","star",known.favorite?t("取消收藏","Unpin"):t("收藏","Pin"),`data-value="${esc(p.path)}" aria-pressed="${known.favorite}"`):""}</div>`;
 });
 $("#projects").innerHTML=items.join("")||`<div class="hint">${t("没有匹配的项目，可选择文件夹。","No matching project. Choose a folder.")}</div>`;
}
async function show(id){
 if(id===section){hide();return}
 if(id==="folder"){
  drawer(id,t("我的项目","Projects"),`${button("browse",t("打开项目文件夹","Open a folder"),"plus","secondary full")}
  <div class="row pad"><input id="path" spellcheck="false" placeholder="${t("搜索项目或粘贴路径","Search or paste a path")}">${square("pathOpen","next",t("打开","Open"))}</div>
  <h3>${t("收藏与本机项目","Pinned & local projects")}</h3><div class="list" id="projects"></div>`);
  projectRows(state.projects);
  projects=await rpc("find",{text:""});
  if(!$("#projects"))return;
  projects=[...state.projects.slice().sort((a,b)=>+b.favorite-+a.favorite), ...projects.filter(p=>!state.projects.some(h=>h.path===p.path))];
  const filter=()=>projectRows(projects.filter(p=>(p.path+p.label).toLowerCase().includes($("#path").value.trim().toLowerCase())));
  $("#path").oninput=filter;filter();
  $("#path").onkeydown=e=>{if(e.key==="Enter"&&!e.isComposing)$('[data-act="pathOpen"]').click()};
 } else if(id==="models"){
  if(!state.online){drawer(id,t("模型与 API","Models & API"),`<p class="hint">${t("已锁定离线。重启后可以切换模型。","Offline until restart.")}</p>`);return}
  drawer(id,t("模型与 API","Models & API"),`
   ${button("add",t("接入模型","Connect a model"),"plus","primary full")}
   <h3>${t("默认账号","Default account")}</h3>
   ${line("select",t("ChatGPT 登录","ChatGPT login"),t("使用本机 Codex","Use local Codex"),"chat",state.selected===null&&state.mode==="codex","")}
   <h3>${t("自定义模型","Custom models")}</h3><div class="list">
   ${state.models.map((p,i)=>`<div class="pair">${line("select",p.model,p.ready?wires[p.wire]+" · "+p.base:t("需要密钥","Key required"),"models",state.selected===i&&state.mode==="codex",i)}${square("edit","edit",t("编辑","Edit"),`data-value="${i}"`)}</div>`).join("")||`<p class="hint">${t("填入地址和密钥，即可查询服务商的模型列表。","Connect an API to find available models.")}</p>`}</div>
   ${!state.cli?`<p class="hint warn">${t("使用模型需要安装本机 Codex CLI。","Install Codex CLI to use models.")}</p>`:""}`);
 }else if(id==="compass"){
  drawer(id,t("运行方式","Run mode"),`<div class="list">
   ${line("mode",t("本机 Codex","Local Codex"),state.cli?modelName():t("未找到 Codex CLI","Codex CLI not found"),"terminal",state.mode==="codex","codex",!state.cli||!state.online)}
   ${line("mode",t("隔离运行","Isolated Codex"),state.sandbox&&state.isolatedReady?t("OpenAI API 单独计费","OpenAI API charges apply"):t("需隔离工具与 FON_OPENAI_API_KEY","Needs sandbox & FON_OPENAI_API_KEY"),"shield",state.mode==="isolated","isolated",!state.online||!state.sandbox||!state.isolatedReady)}
   ${line("mode",t("本地检查","Local checks"),t("在副本中检查，不调用 AI","Check the copy without AI"),"check",state.mode==="inspect","inspect")}</div>
   <p class="hint">${t("切换模式不会发送任务。联网前可核对项目、权限和发送内容。","Review your project, permissions and request before each online turn.")}</p>`);
 }else if(id==="lab"){
  drawer(id,t("实验室","Lab"),`${line("demo",t("体验一次完整修改","Try an offline edit"),t("修改、检查、审查与恢复","Edit, check, review and restore"),"lab")}
  <div class="hint">${t("用临时项目演示整个流程。无需登录，不使用模型额度。","A temporary project, no sign-in or model calls.")}</div>`);
 }else if(id==="diff"){
  const d=state.task;
  drawer(id,t("查看改动","Changes"),d?`${crumb(d)}${d.patch?diff(d.patch):`<p class="hint">${t("暂无待写回的改动","No pending changes")}</p>`}${d.log?`<details><summary>${t("检查日志","Check log")}</summary><pre>${esc(d.log)}</pre></details>`:""}${d.page==="Results"?button("hide",t("回到成果页","Show results"),"back","secondary full"):""}`:line("folder",t("选择项目","Select project"),t("打开项目查看待审查的改动","Open a project to review pending changes"),"folder"),true);
 }else if(id==="settings"||id==="safety"){
  drawer("settings",t("设置","Settings"),`<h3>${t("联网权限","Network access")}</h3>${state.online?line("lock",t("锁定离线","Lock offline"),t("本次启动期间停用联网功能","Until you restart mOne"),"lock"): `<p class="hint">${t("已锁定离线，重启后可恢复。","Offline until restart.")}</p>`}
   <h3>${t("界面语言","Language")}</h3><div class="list">
   ${line("lang","简体中文","","",state.lang==="zh","zh")}
   ${line("lang","English","","",state.lang==="en","en")}</div>
   <h3>${t("本机环境","Local environment")}</h3>
   <div class="hint break">mOne v${esc(state.version)}<br>Codex · ${esc(state.cli||t("未检测到","Not detected"))}<br>${t("隔离工具","Sandbox")} · ${esc(state.sandbox||t("未安装","Not installed"))}</div>`);
 }
}
function editModel(index=null,clone=false){
 editIndex=index;duplicate=clone;
 const p=state.models[index];wire=p?.wire||"responses";
 drawer("models",clone?t("同一 API 添加模型","Add on same API"):p?t("编辑模型","Edit model"):t("接入模型","Connect a model"),`
 <div id="protocols">${Object.entries(wires).map(([key,name])=>button("wire",name,"","",`data-value="${key}"`)).join("")}</div>
 <label for="base" class="field">Base URL</label><input id="base" spellcheck="false" autocomplete="off" placeholder="https://api.example.com/v1">
 <p id="target" class="sub tiny pad"></p>
 <label for="secret" class="field">API Key</label><div class="row"><input id="secret" type="password" autocomplete="new-password" spellcheck="false">${square("eye","eye",t("显示或隐藏密钥","Show or hide key"))}</div>
 <label class="row"><input type="checkbox" id="remember" ${p?.temporary?"":"checked"}>${t("用 Windows 账户加密保存密钥","Protect key with Windows account")}</label>
 <label for="model" class="field">${t("模型 ID","Model ID")}</label>
 <div class="row"><input id="model" autocomplete="off" spellcheck="false" placeholder="${t("检测或手动填写","Find or enter ID")}">${button("lookup",t("检测模型","Find models"),"search","secondary",`id="detect"`)}</div>
 <div id="results"></div>
 <p class="sub tiny pad">${t("检测会带密钥查询 /models，不发送任务或代码。请选择支持工具调用的模型。","Find uses your key to query /models. Choose a model with tool support.")}</p>
 <div class="actions spread">${button("backModels",t("返回","Back"),"back")}${button("save",t("保存并使用","Save & use"),"check","primary")}</div>
 ${p&&!clone?`<div class="actions">${button("duplicate",t("同 API 新增","Duplicate"),"copy","quiet")}${button("delete",t("删除","Delete"),"trash","danger")}</div>`:""}
 `,true);
 $("#base").value=p?.base||"";
 $("#model").value=clone?"":p?.model||"";
 $("#base").oninput=()=>protocol();
 $("#secret").oninput=()=>invalidate(true);
 $("#model").oninput=()=>delete $("#model").dataset.detected;
 $("#secret").onkeydown=e=>{if(e.key==="Enter"&&!$("#model").value&&!e.isComposing)$("#detect").click()};
 protocol();
}
function splitURL(){
 const raw=$("#base").value.trim().replace(/\/+$/,"");
 const detected=Object.keys(suffix).find(k=>raw.split("://")[1]?.endsWith(suffix[k]));
 return [detected?raw.slice(0,-suffix[detected].length):raw,detected];
}
function protocol(change){
 const [base,detected]=splitURL();
 if(change&&detected&&change!==detected)$("#base").value=base;
 wire=change||detected||wire;
 document.querySelectorAll("#protocols button").forEach(b=>b.classList.toggle("chosen",b.dataset.value===wire));
 $("#target").textContent="→ "+(base||"https://api.example.com/v1")+suffix[wire];
 const p=state.models[editIndex];
 $("#secret").placeholder=p?.hasKey&&base===p.base?t("留空沿用当前密钥","Blank keeps current key"):t("只填密钥，本机服务可留空","Key only, optional for loopback");
 invalidate(true);
}
function fields(){
 return {base:$("#base").value,key:$("#secret").value,wire,model:$("#model").value,remember:$("#remember").checked,index:editIndex,duplicate};
}
function invalidate(changed=false){
 if(changed&&$("#model").dataset.detected){
  $("#model").value="";delete $("#model").dataset.detected;
 }
 cancelLookup();$("#inlineError").hidden=true;$("#results").replaceChildren();
 $("#detect").innerHTML=icon("search")+t("检测模型","Find models");
}
async function lookup(){
 if(lookupRunning){invalidate();return}
 invalidate();
 const token=lookupToken;
 lookupRunning=true;
 $("#detect").innerHTML='<span class="spinner"></span>'+t("取消","Cancel");
 try{
  await rpc("lookup",fields());
  let ids=null;
  while(token===lookupToken&&!ids){
   await wait(110);
   if(token!==lookupToken)return;
   ids=await rpc("lookupPoll");
  }
  if(token!==lookupToken)return;
  if(ids.length===1&&!$("#model").value){$("#model").value=ids[0];$("#model").dataset.detected="1";toast(t("已填入模型 ID","Model ID filled"));return}
  $("#results").innerHTML=`<input id="filter" placeholder="${t("搜索模型","Search models")} · ${ids.length}"><div id="choices"></div>`;
  const filter=()=>{
   const term=$("#filter").value.trim().toLowerCase();
   const filtered=ids.filter(x=>x.toLowerCase().includes(term));
   $("#choices").innerHTML=filtered.slice(0,150).map(x=>button("pick",x,"","",`data-value="${esc(x)}"`)).join("")||`<p class="hint">${t("没有匹配的模型","No matches")}</p>`;
   if(filtered.length>150)$("#choices").insertAdjacentHTML("beforeend",`<p class="hint">${t("输入关键词查看更多","Narrow the search for more results")}</p>`);
  };
  $("#filter").oninput=filter;filter();$("#filter").focus();
 }catch(err){if(token===lookupToken)fail(err)}
 finally{if(token===lookupToken){lookupRunning=false;$("#detect").innerHTML=icon("search")+t("检测模型","Find models")}}
}

async function update(cmd,fields={}){
 const data=await rpc(cmd,fields);
 state=data;
 if(dialog.open)dialog.close();
 hide();render();
}
async function openProject(path){
 if(!path)return;
 const nameOnly=matches.some(h=>h.path===path&&h.nameOnly);
 await update("open",{path});
 if(nameOnly){draft="";render()}
}
async function act(action,value){
 const d=state.task;
 if(d?.page==="Running"&&!["stop","safety","lock","lockNow","hide","close"].includes(action)){
  toast(t("请等待任务完成，或先停止任务","Wait for completion or stop the task first"));return;
 }
 switch(action){
  case "home":case "new":
   if(action==="new"||d?.page!=="Write")draft="";
   await update("home");$("#prompt")?.focus();return;
  case "folder":case "models":case "settings":case "compass":case "safety":case "lab":case "diff":await show(action);return;
  case "hide":hide();return;
  case "close":dialog.close();return;
  case "backModels":hide();await show("models");return;
  case "add":editModel();return;
  case "edit":editModel(Number(value));return;
  case "duplicate":editModel(editIndex,true);return;
  case "wire":protocol(value);return;
  case "eye":$("#secret").type=$("#secret").type==="password"?"text":"password";return;
  case "pick":$("#model").value=value;$("#model").dataset.detected="1";invalidate();return;
  case "lookup":lookup();return;
  case "save":await update("save",fields());toast(t("模型已保存","Model saved"));return;
  case "delete":
   deleteIndex=editIndex;
   modal(t("删除这个配置？","Delete this profile?"),`<p class="hint break">${esc(state.models[deleteIndex].model)} · ${esc(state.models[deleteIndex].base)}</p>`,"deleteNow",t("确认删除","Delete"));return;
  case "deleteNow":await update("delete",{index:deleteIndex});await show("models");return;
  case "select":{
   const i=value===""?null:Number(value);
   if(i!==null&&!state.models[i].ready){editModel(i);return}
   await update("select",{index:i});
   toast(state.cli?label():t("已保存。运行模型需要本机 Codex CLI。","Saved. Install Codex CLI to run a model."));return;
  }
  case "lock":modal(t("锁定离线？","Lock offline?"),`<p class="hint">${t("将停止正在运行的任务并禁用联网，重启后恢复。已发出的请求无法撤回。","Stops the current task and disables network access until restart. Sent requests cannot be recalled.")}</p>`,"lockNow",t("锁定离线","Lock offline"));return;
  case "lockNow":await update("lock");return;
  case "mode":await update("mode",{mode:value});return;
  case "lang":await update("lang",{lang:value});return;
  case "browse":await openProject(await rpc("browse"));return;
  case "open":await openProject(value);return;
  case "pathOpen":{
   const text=$("#path").value.trim().replace(/^"|"$/g,"");
   if(/^[a-z]:[\\/]/i.test(text))await openProject(text);
   else if($("#projects .line"))await openProject($("#projects .line").dataset.value);
   else await openProject(await rpc("browse"));return;
  }
  case "favorite":await update("favorite",{path:value});await show("folder");return;
  case "demo":draft="";await update("demo");return;
  case "idea":{
   const area=$("#prompt");
   area.value=[t("帮我添加一个功能，","Add a feature that "),t("帮我定位并修复这个问题，","Find and fix this issue: "),t("帮我优化这个界面，","Improve this interface: ")][Number(value)];
   area.oninput();area.focus();return;
  }
  case "send":await send();return;
  case "approve":case "cancel":{
   const clear=action==="approve"&&["Consent","Discard"].includes(d?.page);
   await update(action,{revision:state.revision});
   if(clear){draft="";if(state.task?.page==="Write")render()}
   return;
  }
  case "apply":case "restore":case "refine":case "stop":await update(action);return;
 }
}
document.addEventListener("click",async e=>{
 const b=e.target.closest("[data-act]");
 if(!b||busy||b.disabled)return;
 const action=b.dataset.act;
 b.classList.remove("tapped");void b.offsetWidth;b.classList.add("tapped");
 tip.classList.remove("show");busy=true;
 const delay=setTimeout(()=>document.body.style.cursor="progress",300);
 try{await act(action,b.dataset.value)}
 catch(err){
  if(["approve","cancel"].includes(action)){
   dialog.close();state=await rpc("init");render();
  }
  fail(err);
 }finally{busy=false;clearTimeout(delay);document.body.style.cursor=""}
});
$("#shade").dataset.act="hide";
document.addEventListener("keydown",e=>{
 if(e.key==="Escape"&&!dialog.open&&!panel.hidden&&!busy)hide();
});
window.addEventListener("resize",()=>{if(dialog.open&&dialog.onscroll)dialog.onscroll()});
async function start(){
 background();
 state=await rpc("init");
 render();
 if(state.initial)await openProject(state.initial);
}
start().catch(fail);
