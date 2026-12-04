const {test}=require('node:test');
const assert=require('node:assert/strict');
const vm=require('node:vm');
const fs=require('node:fs');
const context={window:{},setTimeout,clearTimeout};
vm.runInNewContext(fs.readFileSync(require('node:path').join(__dirname,'../frontend/module.js'),'utf8'),context);
const UI=context.window.EscrowTrade;
const order={id:1,order_no:'202611211430250731',buyer:1,seller:2,creator:1,title:'<img src=x onerror=alert(1)>',description:'<script>alert(1)</script>',delivery:'<iframe src=evil>',quote:{principal:'100.00',fee:'1.00',buyer_total:'100.50',buyer_fee:'0.50',seller_fee:'0.50',seller_net:'99.50'},days:3,rate_bps:100,fee_mode:'split',start:'delivery',expiry:'auto',state:'delivered',created_at:1,deadline:2};
test('user-provided title, contract, delivery and evidence are escaped',()=>{
 const html=UI.detailHtml({order,history:[{action:'dispute',actor:2,note:'<img onerror=evil>',created_at:1}]},1,false);
 assert(!html.includes('<script>'));assert(!html.includes('<img'));assert(!html.includes('<iframe'));assert(html.includes('&lt;script&gt;'));assert(html.includes('&lt;img'));
});
test('buyer sees receipt and refund request; seller cannot refund an ordinary delivered order',()=>{
 const buyer=UI.detailHtml({order},1,false),seller=UI.detailHtml({order},2,false);
 assert(buyer.includes('data-action="complete"'));assert(!seller.includes('data-action="complete"'));
 assert(buyer.includes('data-action="refund_request"'));assert(!seller.includes('data-action="refund"'));
});
test('seller only sees agree-refund after the buyer requested it',()=>{
 for(const state of Object.keys(UI.labels)){
  const html=UI.detailHtml({order:{...order,state}},2,false);
  assert.equal(html.includes('data-action="refund"'),state==='refund_requested',state);
 }
 assert(!UI.detailHtml({order:{...order,state:'refund_requested'}},1,false).includes('data-action="refund"'));
});
test('order identity uses community number and name without exposing internal UID',()=>{
 const html=UI.detailHtml({order,people:[{user_id:1,nickname:'买家昵称',community_id:'189029428',avatar_url:'/avatar.png'},{user_id:2,nickname:'卖家昵称',community_id:'307170707',avatar_url:'https://cdn.example.com/avatar.png'}],history:[{actor:1,action:'fund',created_at:1,note:''}]},1,false);
 assert(html.includes('189029428'));assert(html.includes('307170707'));assert(html.includes('买家昵称'));assert(html.includes('卖家头像'));assert(!html.includes('UID'));
});
test('community identity escapes profile content and rejects executable avatar URLs',()=>{
 const html=UI.personHtml({nickname:'<script>alert(1)</script>',community_id:'<b>123</b>',avatar_url:'javascript:alert(1)'},'交易对方');
 assert(html.includes('&lt;script&gt;'));assert(html.includes('&lt;b&gt;'));assert(!html.includes('javascript:'));assert(!html.includes('<img'));
});
test('disputed orders do not offer manual receipt or buyer payment',()=>{
 const html=UI.detailHtml({order:{...order,state:'disputed'}},1,false);
 for(const a of ['complete','fund','accept','deliver','refund_request'])assert(!html.includes(`data-action="${a}"`));
});
test('administrative arbitration appears only for held orders',()=>{
 assert(UI.detailHtml({order},0,true).includes('data-action="admin_release"'));
 for(const state of ['completed','refunded','cancelled','pending','awaiting_payment'])assert(!UI.detailHtml({order:{...order,state}},0,true).includes('data-action="admin_release"'));
});
test('all terminal orders have no financial actions',()=>{
 for(const state of ['completed','refunded','cancelled'])for(const me of [1,2])assert(!UI.detailHtml({order:{...order,state}},me,false).includes('data-action='));
});
function deferred(){let resolve,reject;const promise=new Promise((a,b)=>{resolve=a;reject=b;});return {promise,resolve,reject};}
test('late lookup success cannot overwrite the newer community number',async()=>{
 const a=deferred(),b=deferred(),states=[];
 const lookup=UI.createCommunityLookup(v=>v==='1001'?a.promise:b.promise,s=>states.push(s),0);
 const first=lookup.update('1001',true);await Promise.resolve();
 const second=lookup.update('1002',true);await Promise.resolve();
 b.resolve({user_id:2,community_id:'1002',nickname:'新用户'});await second;
 a.resolve({user_id:1,community_id:'1001',nickname:'旧用户'});await first;
 assert.equal(lookup.state().person.user_id,2);assert.equal(lookup.state().value,'1002');lookup.destroy();
});
test('clearing a community number invalidates an outstanding lookup immediately',async()=>{
 const a=deferred(),lookup=UI.createCommunityLookup(()=>a.promise,()=>{},0);
 const first=lookup.update('1001',true);await Promise.resolve();await lookup.update('');
 assert.equal(lookup.state().person,null);assert.equal(lookup.state().status,'empty');
 a.resolve({user_id:1,community_id:'1001'});await first;assert.equal(lookup.state().status,'empty');lookup.destroy();
});
test('a missing or remapped user leaves an inline error and no confirmed identity',async()=>{
 const lookup=UI.createCommunityLookup(async()=>{throw new Error('未找到该社区号对应的用户');},()=>{},0);
 await lookup.update('999999',true);assert.equal(lookup.state().status,'error');assert.equal(lookup.state().person,null);assert(lookup.state().message.includes('未找到'));lookup.destroy();
 const mismatch=UI.createCommunityLookup(async()=>({user_id:2,community_id:'other'}),()=>{},0);
 await mismatch.update('1002',true);assert.equal(mismatch.state().status,'error');assert.equal(mismatch.state().person,null);mismatch.destroy();
});
test('a stale lookup error cannot replace a newer successful identity',async()=>{
 const a=deferred(),lookup=UI.createCommunityLookup(v=>v==='old'?a.promise:Promise.resolve({user_id:2,community_id:v}),()=>{},0);
 const old=lookup.update('old',true);await Promise.resolve();await lookup.update('new',true);
 a.reject(new Error('旧错误'));await old;assert.equal(lookup.state().status,'found');assert.equal(lookup.state().value,'new');lookup.destroy();
});

test('order rows use explicit roles, only the guarantee period and the native currency display name',()=>{
 const row={...order,state:'funded',deadline:0,currency:'credit',currency_name:'硬币',fee_mode:'split'};
 const buyer=UI.orderRowHtml(row,1,'余额'),seller=UI.orderRowHtml(row,2,'余额');
 assert(buyer.includes('我是买家'));assert(seller.includes('我是卖家'));
 assert(buyer.includes('担保周期3天，将在卖家发货后开始计算。'));assert(buyer.includes('202611211430250731'));assert(!buyer.includes('#1'));assert(!buyer.includes('双方各半'));assert(!buyer.includes('credit'));
 assert(buyer.includes('100.00 <span class="et-unit">硬币</span>'));
});
test('historical order currency takes precedence over the currently configured currency',()=>{
 const html=UI.orderRowHtml({...order,currency:'money',currency_name:'元'},1,'硬币');
 assert(html.includes('>元</span>'));assert(!html.includes('硬币'));
});
test('order card content and currency names cannot inject markup',()=>{
 const html=UI.orderRowHtml({...order,currency_name:'<img src=x onerror=evil>'},1,'硬币');
 assert(!html.includes('<img'));assert(html.includes('&lt;img'));
});

test('only the two requested state labels change and the filters include all orders and lifecycle groups',()=>{
 assert.equal(UI.labels.funded,'待发货');assert.equal(UI.labels.delivered,'待确认收货');
 assert.equal(UI.labels.refund_requested,'退款协商中');assert.equal(UI.labels.completed,'交易完成');
 assert.deepEqual(Object.values(UI.scopes),['全部订单','进行中','已完成','有争议']);
});
test('countdown handles day boundaries and expiry without negative time',()=>{
 assert.equal(UI.countdownText(100000,9999),'担保周期剩余1天1小时0分钟1秒');
 assert.equal(UI.countdownText(1001,1000),'担保周期剩余0天0小时0分钟1秒');
 assert.equal(UI.countdownText(1001,1001),'担保周期已到期，等待系统处理');
 assert.equal(UI.countdownText(1001,2000),'担保周期已到期，等待系统处理');
});
test('shipment-based and payment-based snapshots have accurate pending and running periods',()=>{
 const before={...order,state:'funded',deadline:0,start:'delivery'};
 assert(UI.periodHtml(before,100).includes('将在卖家发货后开始计算。'));
 assert(!UI.periodHtml(before,100).includes('data-countdown'));
 assert(UI.periodHtml({...before,start:'payment'},100).includes('将在买家付款后开始计算。'));
 const running=UI.periodHtml({...order,state:'delivered',deadline:100+86400+3661},100);
 assert(running.includes('担保周期剩余1天1小时1分钟1秒'));assert(running.includes('data-countdown'));
 assert(UI.periodHtml({...order,state:'funded',start:'payment',deadline:200},100).includes('data-countdown'));
});
test('refunds, disputes and terminal orders do not show an automatic-release countdown',()=>{
 for(const state of ['refund_requested','disputed']){
  const html=UI.periodHtml({...order,state,deadline:200},100);
  assert(html.includes('自动放款已暂停'));assert(!html.includes('data-countdown'));
 }
 for(const state of ['completed','refunded','cancelled']){
  const html=UI.periodHtml({...order,state,deadline:200},100);
  assert(html.includes('担保周期3天'));assert(!html.includes('data-countdown'));assert(!html.includes('开始计算'));
 }
});
test('the countdown follows server time and a monotonic clock instead of the user wall clock',()=>{
 let monotonic=100,wall=9999999999999;const clock=UI.createServerClock(()=>monotonic,()=>wall);
 clock.sync(1000);monotonic+=5000;wall=0;assert.equal(clock.now(),1005);
 clock.sync('not a timestamp');monotonic+=60000;assert.equal(clock.now(),1065);
 clock.sync(9000);assert.equal(clock.now(),9000);
});
test('all visible orders share one timer, which can pause, resume and be destroyed',()=>{
 let now=1000,scheduled=0,cancelled=0,callback;
 const nodes=Array.from({length:20},()=>({textContent:'',getAttribute:()=>String(100000)}));
 const ticker=UI.createCountdownTicker({root:{querySelectorAll:()=>nodes},now:()=>now,schedule:(fn,delay)=>{assert.equal(delay,1000);scheduled++;callback=fn;return scheduled;},cancel:()=>cancelled++});
 ticker.start();ticker.start();assert.equal(scheduled,1);assert.equal(nodes[0].textContent,UI.countdownText(100000,1000));
 now+=3;callback();assert(nodes.every(n=>n.textContent===UI.countdownText(100000,1003)));
 ticker.stop();assert.equal(cancelled,1);now+=100;ticker.start();assert.equal(scheduled,2);assert.equal(nodes[0].textContent,UI.countdownText(100000,1103));
 ticker.destroy();ticker.start();assert.equal(cancelled,2);assert.equal(scheduled,2);
});
test('numeric references remain exact strings and currency units follow balance values',()=>{
 const code='202611211430250019';
 const html=UI.orderRowHtml({...order,order_no:code},1,'硬币',100);
 assert(html.includes(code));assert(UI.detailHtml({order:{...order,order_no:code}},1,false).includes(code));
 const balance=UI.balanceHtml('500','硬币');assert(balance.indexOf('500')<balance.indexOf('硬币'));
 assert(!UI.balanceHtml(null,'硬币').includes('硬币'));
 assert(!UI.balanceHtml('1','<script>').includes('<script>'));
});

test('an empty community input has no instruction text and clears the previous identity',async()=>{
 const lookup=UI.createCommunityLookup(async value=>({user_id:2,community_id:value,nickname:'对方'}),()=>{},0);
 assert.equal(lookup.state().message,'');assert.equal(lookup.state().status,'empty');
 await lookup.update('1002',true);assert.equal(lookup.state().status,'found');
 await lookup.update('');assert.equal(lookup.state().message,'');assert.equal(lookup.state().person,null);lookup.destroy();
});
test('quota contact remains plain text unless a safe service link is configured',()=>{
 const message='订单数超出限额，解除订单限制请联系论坛客服。';
 assert.equal(UI.orderLimitMessageHtml(message,''),message);
 assert.equal(UI.orderLimitMessageHtml(message,'javascript:alert(1)'),message);
 assert.equal(UI.orderLimitMessageHtml(message,'//evil.example/path'),message);
 assert.equal(UI.orderLimitMessageHtml(message,'/\\evil.example'),message);
 const html=UI.orderLimitMessageHtml(message,'https://www.usd.fan/u/support?a=1&b=2');
 assert(html.includes('href="https://www.usd.fan/u/support?a=1&amp;b=2"'));assert(html.includes('>联系论坛客服</a>'));
 assert(UI.orderLimitMessageHtml(message,'/u/support').includes('href="/u/support"'));
 assert(!UI.orderLimitMessageHtml('<script>'+message,'/u/support').includes('<script>'));
});
test('administrative balances keep integer and decimal currencies separate with units after values',()=>{
 const currencies=[{key:'credit',name:'硬币',decimals:0},{key:'money',name:'元',decimals:2}];
 const html=UI.ledgerStatsHtml([{currency:'credit',decimals:0,total:'1200'},{currency:'money',decimals:2,total:'12345'}],'total',currencies,currencies[0]);
 assert.equal(html,'1200 <span class="et-stat-unit">硬币</span> / 123.45 <span class="et-stat-unit">元</span>');
 assert.equal(UI.ledgerStatsHtml([],'total',currencies,currencies[0]),'0 <span class="et-stat-unit">硬币</span>');
 assert(!UI.ledgerStatsHtml([{currency:'x',decimals:0,total:'3'}],'total',[{key:'x',name:'<img>'}],{}).includes('<img>'));
});

test('order amounts keep the currency unit while the guarantee period omits it',()=>{
 const html=UI.detailHtml({order:{...order,currency:'credit',currency_name:'硬币'}},1,false);
 assert(html.includes('100.00 <span class="et-money-unit">硬币</span>'));
 assert(html.includes('3 天 · 费率 1%'));assert(!html.includes('3 天 / 硬币'));assert(!html.includes(' / credit / '));
 assert(!UI.detailHtml({order:{...order,currency_name:'<script>'}},1,false).includes('<script>'));
});

test('only the invited participant is prompted to confirm terms',()=>{
 const pending={...order,state:'pending',creator:1};
 assert.equal(UI.statusLabel(pending,2,false),'待您确认条款');assert.equal(UI.statusLabel(pending,1,false),'待对方确认');assert.equal(UI.statusLabel(pending,0,true),'待对方确认');
 assert(UI.orderRowHtml(pending,2,'硬币',100).includes('待您确认条款'));
 assert(UI.detailHtml({order:pending},2,false).includes('待您确认条款'));
 assert.equal(UI.statusLabel({...pending,creator:2},1,false),'待您确认条款');
});
test('rounding notes are hidden for site absorption and match the selected customer payer',()=>{
 for(const payer of ['site','buyer','seller']){
  const html=UI.detailHtml({order:{...order,split_remainder:payer}},1,false);
  if(payer==='site')assert(!html.includes('不足一个最小货币单位'));
  else assert(html.includes('均摊差额由'+(payer==='buyer'?'买家':'卖家')+'承担'));
 }
 assert(!UI.detailHtml({order:{...order,fee_mode:'buyer',split_remainder:'seller'}},1,false).includes('均摊差额'));
});
test('details remove the guarantor caption and standalone intervention action, with one receipt confirmation label',()=>{
 const html=UI.detailHtml({order},1,false);
 assert(!html.includes('论坛担保'));assert(!html.includes('data-action="dispute"'));assert(html.includes('确认收货并放款'));assert(!html.includes('确认确认'));
 assert(html.includes('data-action="refund_request"'));
});

test('relative fee choices map correctly for both buyer and seller initiation',()=>{
 for(const role of ['buyer','seller']){
  assert.equal(UI.absoluteFeeMode('self',role),role);
  assert.equal(UI.absoluteFeeMode('other',role),role==='buyer'?'seller':'buyer');
  assert.equal(UI.absoluteFeeMode('split',role),'split');
 }
 const o={...order,fee_mode:'buyer'};
 assert.equal(UI.feeModeLabel(o,1,false),'我承担');assert.equal(UI.feeModeLabel(o,2,false),'对方承担');assert.equal(UI.feeModeLabel(o,0,true),'买家承担');
 assert.equal(UI.feeModeLabel({...o,fee_mode:'seller'},2,false),'我承担');assert.equal(UI.feeModeLabel({...o,fee_mode:'split'},1,false),'双方各自承担');
});
test('payment wording is addressed to the buyer and includes the native currency unit',()=>{
 const o={...order,state:'awaiting_payment',currency:'credit',currency_name:'硬币'};
 assert.equal(UI.statusLabel(o,1,false),'待您付款');assert.equal(UI.statusLabel(o,2,false),'待买家付款');assert.equal(UI.statusLabel(o,0,true),'待买家付款');
 const html=UI.detailHtml({order:o},1,false);assert(html.includes('支付 100.50 硬币 到托管账户'));assert(!html.includes('并托管'));
});

test('fiat reference values use exact decimal division and display rounding',()=>{
 assert.equal(UI.exchangeValue('500','100'),'5');
 assert.equal(UI.exchangeValue('123.45','100'),'1.23');
 assert.equal(UI.exchangeValue('1','0.1'),'10');
 assert.equal(UI.exchangeValue('0.1','0.3'),'0.33');
 assert.equal(UI.exchangeValue('1','8'),'0.13');
 assert.equal(UI.exchangeValue('0.00000001','100'),'< 0.01');
 assert.equal(UI.exchangeValue('0','100'),'0');
 for(const rate of ['0','-1','1e2','NaN','', '1.123456789'])assert.equal(UI.exchangeValue('500',rate),null);
 for(const amount of ['','1e5','-1','abc','1.2.3'])assert.equal(UI.exchangeValue(amount,'100'),null);
});
test('conversion needs its switch, valid rate and unit; an unset configuration keeps the full amount field',()=>{
 const c={min_amount:'1',max_amount:'10000',exchange_rate:'100',exchange_currency:'美元'};
 assert.equal(UI.exchangeActive(c),false);
 assert.equal(UI.exchangeActive({...c,exchange_enabled:true}),true);
 assert.equal(UI.exchangeActive({...c,exchange_enabled:true,exchange_currency:''}),false);
 assert.equal(UI.exchangeActive({...c,exchange_enabled:true,exchange_rate:'0'}),false);
 assert(!UI.amountFieldHtml(c,'硬币','amount-test').includes('data-exchange-value'));
 const html=UI.amountFieldHtml({...c,exchange_enabled:true},'硬币','amount-test');
 assert(html.includes('data-exchange-value'));assert(html.includes('has-exchange'));
 assert(html.indexOf('name="amount"')<html.indexOf('et-amount-unit'));
});
test('currency, fiat unit, field identifiers and the local help image cannot inject markup',()=>{
 const malicious='"><script>alert(1)</script>';
 const html=UI.amountFieldHtml({min_amount:'1',max_amount:'1000',exchange_enabled:true,exchange_rate:'100',exchange_currency:malicious},malicious,malicious);
 assert(!html.includes('<script>'));assert(html.includes('&lt;script&gt;'));
 const help=UI.communityFieldHtml('/assets/',malicious);
 assert(!help.includes('<script>'));assert(help.includes('/assets/images/community-number-guide.svg'));assert(help.includes('role="tooltip"'));assert(help.includes('aria-expanded="false"'));
});

test('history uses actor avatars and removes duplicate creation and delivery notes',()=>{
 const people=[{user_id:1,nickname:'买家昵称',avatar_url:'/buyer.svg'},{user_id:2,nickname:'卖家昵称',avatar_url:'/seller.svg'}];
 const html=UI.historyHtml([{actor:2,action:'deliver',note:'重复交付文字',created_at:2},{actor:1,action:'create',note:'重复创建文字',created_at:1}],people,order);
 assert(html.includes('/buyer.svg'));assert(html.includes('/seller.svg'));assert(html.includes('卖家已发货'));assert(html.includes('卖家昵称 · 卖家'));
 assert(!html.includes('重复交付文字'));assert(!html.includes('重复创建文字'));assert(!html.includes('UID'));
});
test('refund and arbitration evidence remains escaped, with safe fallback avatars',()=>{
 const html=UI.historyHtml([{actor:9,action:'admin_refund',note:'原因<script>evil</script>',created_at:3},{actor:1,action:'refund_dispute',note:'未收到约定商品',created_at:2},{actor:0,action:'expire',note:'自动重复说明',created_at:1}],[{user_id:9,nickname:'站长昵称',avatar_url:'javascript:alert(1)'}],order);
 assert(html.includes('未收到约定商品'));assert(html.includes('原因&lt;script&gt;'));assert(!html.includes('<script>'));assert(!html.includes('javascript:'));assert(html.includes('系统'));assert(html.includes('站长昵称 · 站长'));assert(!html.includes('自动重复说明'));
});
test('balance refresh ignores an older response and any response after destruction',async()=>{
 const a=deferred(),b=deferred(),c=deferred(),queue=[a,b,c],values=[];
 const refresh=UI.createBalanceRefresher(()=>queue.shift().promise,data=>values.push(data.balance));
 const first=refresh.refresh(),second=refresh.refresh();b.resolve({balance:'400'});await second;a.resolve({balance:'100'});await first;assert.deepEqual(values,['400']);
 const last=refresh.refresh();refresh.destroy();c.resolve({balance:'500'});await last;assert.deepEqual(values,['400']);
});
test('balance refresh errors reach the caller without overwriting the last balance',async()=>{
 const values=[],refresh=UI.createBalanceRefresher(async()=>{throw Error('余额读取失败');},data=>values.push(data));
 await assert.rejects(refresh.refresh(),/余额读取失败/);assert.equal(values.length,0);refresh.destroy();
});
