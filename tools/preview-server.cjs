// Serve only the public preview fixture and its assets, never the workspace.
const http=require('node:http'),fs=require('node:fs'),path=require('node:path');
const root=path.resolve(__dirname,'..');
const routes=new Map([
 ['/', ['preview/index.html','text/html; charset=utf-8']],
 ['/admin',['preview/admin.html','text/html; charset=utf-8']],
 ['/frontend/images/community-number-guide.svg',['frontend/images/community-number-guide.svg','image/svg+xml']],
 ['/frontend/module.js',['frontend/module.js','text/javascript; charset=utf-8']],
 ['/frontend/module.css',['frontend/module.css','text/css; charset=utf-8']],
 ['/frontend/admin.js',['frontend/admin.js','text/javascript; charset=utf-8']],
 ...['shield-check','refresh-cw','x','arrow-down','clock','circle-question-mark','chevron-down','check','external-link'].map(name=>['/frontend/icons/'+name+'.svg',['frontend/icons/'+name+'.svg','image/svg+xml']])
]);
const avatar='<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96" viewBox="0 0 96 96"><rect width="96" height="96" rx="48" fill="#d4e9df"/><circle cx="48" cy="34" r="17" fill="#32765d"/><path d="M16 89c0-24 13-36 32-36s32 12 32 36" fill="#32765d"/></svg>';
http.createServer((req,res)=>{
 const name=new URL(req.url,'http://127.0.0.1').pathname;
 res.setHeader('Cache-Control','no-store');res.setHeader('X-Content-Type-Options','nosniff');
 if(name==='/avatar.svg'){res.writeHead(200,{'Content-Type':'image/svg+xml'});res.end(avatar);return;}
 const route=routes.get(name);if(!route){res.writeHead(404);res.end('Not found');return;}
 res.writeHead(200,{'Content-Type':route[1]});res.end(fs.readFileSync(path.join(root,route[0])));
}).listen(8834,'127.0.0.1',()=>process.stdout.write('Local escrow preview ready on port 8834\n'));
