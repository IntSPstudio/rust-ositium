import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { JSDOM } from "jsdom";

test("connected books, drafts and Logger stay scoped to the signed-in workspace", async () => {
  const {window} = new JSDOM(readFileSync("dist/index.html","utf8"),{url:"http://localhost/"});
  const {document} = window;
  const $ = selector => document.querySelector(selector);
  const tick = () => new Promise(resolve => setImmediate(resolve));
  const click = async selector => { $(selector).click(); await tick() };
  const submit = async selector => {
    $(selector).dispatchEvent(new window.Event("submit",{cancelable:true}));
    await tick();
  };
  window.matchMedia = () => ({matches:true,addEventListener(){}});
  window.HTMLDialogElement.prototype.showModal = function () { this.open = true };
  window.HTMLDialogElement.prototype.close = function () { this.open = false };
  const address="http://127.0.0.1:8000";
  const books = [{id:"12",name:"Shared",pages:null,news_enabled:null,archived:false}];
  const saved = {id:"8",title:"First",content:"Line\r\nTwo",revision:"a".repeat(64)};
  let localCalls=0, key="", conflict=false, exported;
  const actions=[];
  const log=[];
  window.__TAURI_INTERNALS__ = {
    metadata:{currentWindow:{label:"main"}}, transformCallback:()=>1,
    invoke:async (cmd,args) => {
      switch (cmd) {
        case "plugin:event|listen": return 1;
        case "export_draft": exported=args.markdown;return true;
        case "server_check":
          assert.deepEqual(args,{address,timeout:15});
          return "1ntdb reachable";
        case "server_connect":
          assert.equal(args.previous,key || null);
          assert.equal(args.address,address);
          assert.equal(args.username,"alex");
          if (args.password!=="secret") throw new Error("Incorrect password");
          key=key ? "session-2":"session-1";
          return {key,username:"alex",address,books};
        case "server_disconnect":
          assert.equal(args.key,key);
          key="";
          return;
        case "server_action": {
          assert.equal(args.key,key);
          const op=args.action;
          actions.push(op);
          switch(op.kind) {
            case "books": return books;
            case "pages":
              assert.equal(op.book,12);
              return [{id:"7",name:"Sheet",unsupported:true},{id:"8",name:"First",pinned:true}];
            case "open":
              assert.equal(op.id,8);
              return {...saved};
            case "write":
              if (op.existing) {
                assert.equal(op.existing.id,8);
                assert.equal(op.existing.revision,saved.revision);
                if (conflict) throw new Error("Conflict");
                saved.content=op.content;
                saved.revision="b".repeat(64);
                return {...saved};
              }
              return {id:"9",title:op.title,content:op.content,revision:"c".repeat(64)};
            case "capture": log.push(op.body);return;
            case "history": return log.map((body,i) => ({id:i+1,body,created_at:"2026-03-02T18:00:00Z",references:["1234 · Example"]}));
            default: throw new Error(op.kind);
          }
        }
        case "list_books": localCalls++;return [];
        default: throw new Error(cmd);
      }
    }
  };
  Object.assign(globalThis,{window,document,MutationObserver:window.MutationObserver,Element:window.Element});
  await import("../dist/assets/"+readdirSync("dist/assets").find(s=>s.endsWith(".js")));
  await click("#capture");
  $("#quickText").value="Local draft";
  await click("#cancelQuick");
  await click("#remote");
  assert.ok($("#serverDialog").open);
  $("#address").value=address;
  await click("#checkServer");
  assert.equal($("#serverStatus").textContent,"1ntdb reachable");
  $("#username").value="alex";
  $("#password").value="wrong";
  await submit("#serverForm");
  assert.match($("#serverStatus").textContent,/Incorrect/);
  assert.equal($("#password").value,"");
  $("#remember").checked=true;
  $("#password").value="secret";
  await submit("#serverForm");
  assert.equal(document.body.dataset.screen,"library");
  assert.deepEqual(JSON.parse(window.localStorage.getItem("ositium.servers")),[{address,timeout:15}]);
  assert.match($("#connection").textContent,/alex/);
  assert.equal($("#notebooks strong").textContent,"Shared");
  await click("#notebooks button");
  assert.equal($("#source").value,"Line\nTwo");
  assert.equal($("#pages button").disabled,true);
  assert.equal($("#clipNews").hidden,true);
  await click("#settings");
  assert.ok($("#deletePage").hidden);
  await click("#cancelName");
  await click("#markdown");
  const write = value => {
    $("#source").value=value;
    $("#source").dispatchEvent(new window.Event("input"));
  };
  assert.equal(actions.filter(op=>op.kind==="write").length,0);
  write("Update");
  await click("#save");
  assert.equal(saved.content,"Update");
  conflict=true;
  write("Keep this");
  await click("#home");
  assert.equal(document.body.dataset.screen,"editor");
  assert.match($("#error").textContent,/Conflict/);
  assert.equal($("#copy").hidden,false);
  assert.equal($("#exportDraft").hidden,false);
  await click("#exportDraft");
  assert.equal(exported,"Keep this");
  await click("#connection");
  assert.equal($("#address").readOnly,true);
  assert.equal($("#username").readOnly,true);
  $("#password").value="secret";
  await submit("#serverForm");
  assert.equal(key,"session-2");
  assert.equal($("#source").value,"Keep this");
  await click("#copy");
  $("#nameDialog input").value="Recovery";
  await submit("#nameDialog form");
  assert.deepEqual(actions.at(-1),{kind:"write",book:12,title:"Recovery",content:"Keep this"});
  assert.equal($("#source").value,"Keep this");
  assert.equal($("#exportDraft").hidden,true);
  await click("#capture");
  assert.equal($("#quickText").value,"");
  assert.match($("#captureTarget").textContent,/alex/);
  $("#quickText").value="Server note";
  await submit("#quickForm");
  await click("#home");
  await click("#loggerBook");
  assert.match($("#entries").textContent,/Server note/);
  assert.match($("#entries").textContent,/1234 · Example/);
  assert.equal(localCalls,0);
  await click("#home");
  await click("#chooseWorkspace");
  assert.equal(document.body.dataset.screen,"start");
  assert.equal(key,"");
  assert.equal($("#entries").textContent,"");
  assert.equal($("#source").value,"");
  await click("#local");
  assert.equal(localCalls,1);
  await click("#capture");
  assert.equal($("#quickText").value,"Local draft");
  window.close();
});
