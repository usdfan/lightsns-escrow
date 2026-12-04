(function () {
  'use strict';
  var labels = {pending:'待对方确认',awaiting_payment:'待买家付款',funded:'待发货',delivered:'待确认收货',refund_requested:'退款协商中',disputed:'争议冻结中',completed:'交易完成',refunded:'已全额退款',cancelled:'已取消'};
  var scopes = {all:'全部订单',ongoing:'进行中',completed:'已完成',disputed:'有争议'};
  var actionLabels = {create:'发起交易',accept:'确认条款',fund:'付款托管',deliver:'我已发货',complete:'确认收货并放款',refund_request:'申请退款',refund_dispute:'申请退款并要求平台介入',dispute:'申请站长介入',refund:'卖家同意全额退款',admin_release:'站长裁决放款',admin_refund:'站长裁决退款',expire:'担保到期处理',cancel:'取消交易'};
  function esc(v) { return String(v == null ? '' : v).replace(/[&<>"']/g,function(c){return {'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c];}); }
  function date(n) { return n ? new Date(Number(n)*1000).toLocaleString('zh-CN',{hour12:false}) : '尚未开始'; }
  function absoluteFeeMode(choice,role){return choice==='self'?(role==='seller'?'seller':'buyer'):choice==='other'?(role==='seller'?'buyer':'seller'):choice;}
  function feeModeLabel(o,me,admin){if(o.fee_mode==='split')return '双方各自承担';if(!admin&&(me===o.buyer||me===o.seller))return me===(o.fee_mode==='buyer'?o.buyer:o.seller)?'我承担':'对方承担';return {buyer:'买家承担',seller:'卖家承担'}[o.fee_mode]||o.fee_mode;}
  function rate(bps) { return (Number(bps)/100).toFixed(2).replace(/\.00$/,''); }
  function fee(q, unit) { function value(n){return esc(n)+(unit?' <span class="et-money-unit">'+esc(unit)+'</span>':'');} return '<div class="et-money"><span>商品金额<strong>'+value(q.principal)+'</strong></span><span>论坛手续费<strong>'+value(q.fee)+'</strong></span><span>买家应付<strong>'+value(q.buyer_total)+'</strong><small>含手续费 '+esc(q.buyer_fee)+'</small></span><span>卖家实收<strong>'+value(q.seller_net)+'</strong><small>扣手续费 '+esc(q.seller_fee)+'</small></span></div>'; }
  function button(a,id,title,kind) { return '<button type="button" class="et-btn '+(kind||'')+'" data-action="'+a+'" data-id="'+id+'">'+esc(title||actionLabels[a])+'</button>'; }
  function avatarHtml(person,role,extraClass) {
    person=person||{};
    var name=person.nickname||role||'用户',avatar=String(person.avatar_url||'');
    var safe=/^https?:\/\//i.test(avatar)||(/^\/(?!\/)/.test(avatar));
    var classes='et-avatar'+(extraClass?' '+extraClass:'');
    return safe?'<img class="'+classes+'" src="'+esc(avatar)+'" alt="'+esc(role||'用户')+'头像" referrerpolicy="no-referrer">':'<span class="'+classes+' et-avatar-placeholder" aria-hidden="true">'+esc(Array.from(name)[0]||'人')+'</span>';
  }
  function personHtml(person, role) {
    person=person||{};var name=person.nickname||role||'用户';
    return '<div class="et-person">'+avatarHtml(person,role)+'<span class="et-person-copy"><small>'+esc(role||'交易对方')+'</small><strong>'+esc(name)+'</strong>'+(person.community_id?'<small>社区号 '+esc(person.community_id)+'</small>':'')+'</span></div>';
  }
  function historyHtml(history,people,order) {
    return '<ol class="et-timeline">'+(history||[]).map(function(e){
      var actor=Number(e.actor),role=!actor?'系统':actor===order.buyer?'买家':actor===order.seller?'卖家':'站长',person=(people||[]).find(function(p){return p.user_id===actor;}),name=person&&person.nickname||role;
      var note=['refund_request','refund_dispute','dispute','refund','admin_release','admin_refund'].includes(e.action)&&e.note;
      return '<li>'+avatarHtml(person||{nickname:role},role,'et-history-avatar')+'<div class="et-history-copy"><strong class="et-history-action">'+esc(e.action==='deliver'?'卖家已发货':actionLabels[e.action]||e.action)+'</strong><div class="et-history-meta"><time>'+esc(date(e.created_at))+'</time><span>'+esc(name===role?role:name+' · '+role)+'</span></div>'+(note?'<p class="et-history-note">'+esc(note)+'</p>':'')+'</div></li>';
    }).join('')+'</ol>';
  }
  function createCommunityLookup(request, changed, delay) {
    var sequence=0,timer=null,destroyed=false,pending=Promise.resolve();
    var current={status:'empty',value:'',person:null,message:''};
    function publish(next){current=next;if(!destroyed)changed(current);return current;}
    function update(value,immediate){
      value=String(value||'').trim();
      if(destroyed)return Promise.resolve(current);
      if(value===current.value&&(current.status==='found'||(current.status==='loading'&&timer===null)))return pending;
      var ticket=++sequence;if(timer!==null){clearTimeout(timer);timer=null;}
      if(!value)return Promise.resolve(publish({status:'empty',value:value,person:null,message:''}));
      if(Array.from(value).length>64||/[\u0000-\u001f\u007f]/.test(value))return Promise.resolve(publish({status:'error',value:value,person:null,message:'请输入有效的对方社区号。'}));
      publish({status:'loading',value:value,person:null,message:'正在查询社区号…'});
      function run(){
        timer=null;
        pending=Promise.resolve().then(function(){return request(value);}).then(function(person){
          if(destroyed||ticket!==sequence)return current;
          if(!person||!person.user_id||String(person.community_id)!==value)throw new Error('未找到该社区号对应的用户，请核对后重新输入。');
          return publish({status:'found',value:value,person:person,message:'已找到用户，请核对昵称和头像。'});
        }).catch(function(e){if(destroyed||ticket!==sequence)return current;return publish({status:'error',value:value,person:null,message:e.message||'社区号查询失败，请重试。'});});
        return pending;
      }
      if(immediate||delay===0)return run();
      timer=setTimeout(run,delay==null?350:delay);return pending;
    }
    function cancel(){sequence++;if(timer!==null){clearTimeout(timer);timer=null;}if(current.status==='loading')publish({status:'empty',value:current.value,person:null,message:'请重新核对交易对方。'});}
    return {update:update,state:function(){return current;},cancel:cancel,destroy:function(){destroyed=true;cancel();}};
  }
  function statusLabel(o,me,admin){if(!admin&&o.state==='awaiting_payment'&&me===o.buyer)return '待您付款';return o.state==='pending'&&!admin&&me!==o.creator&&(me===o.buyer||me===o.seller)?'待您确认条款':labels[o.state]||o.state;}
  function remainderNote(o){var payer=o.split_remainder||'buyer';return o.fee_mode==='split'&&['buyer','seller'].includes(payer)?'（不足一个最小货币单位的均摊差额由'+(payer==='buyer'?'买家':'卖家')+'承担）':'';}
  function detailHtml(d, me, admin) {
    var o=d.order,q=o.quote,unit=o.currency_name||o.currency||'', held=['funded','delivered','refund_requested','disputed'].includes(o.state), html='';
    html+='<div class="et-detail-head"><div><small class="et-order-number">订单编号 '+esc(o.order_no||'编号待同步')+'</small><h2>'+esc(o.title)+'</h2></div><span class="et-status et-'+o.state+'">'+esc(statusLabel(o,me,admin))+'</span></div>';
    var people=d.people||[],buyer=people.find(function(p){return p.user_id===o.buyer;}),seller=people.find(function(p){return p.user_id===o.seller;});
    html+='<div class="et-parties">'+personHtml(buyer,'买家')+personHtml(seller,'卖家')+'</div>'+fee(q,unit);
    html+='<dl class="et-meta"><div><dt>担保周期</dt><dd>'+o.days+' 天 · 费率 '+rate(o.rate_bps)+'%</dd></div><div><dt>手续费承担</dt><dd>'+feeModeLabel(o,me,admin)+remainderNote(o)+'</dd></div><div><dt>起算方式</dt><dd>'+(o.start==='payment'?'付款后起算':'交付后起算')+'</dd></div><div><dt>到期方式</dt><dd>'+(o.expiry==='auto'?'已交付且无争议则自动放款；未交付退款':'转站长人工处理')+'</dd></div><div><dt>创建时间</dt><dd>'+date(o.created_at)+'</dd></div><div><dt>担保截止</dt><dd>'+date(o.deadline)+'</dd></div></dl>';
    html+='<h3>商品与交易约定</h3><div class="et-prose">'+esc(o.description)+'</div>';
    if(o.delivery) html+='<h3>交付说明</h3><div class="et-prose">'+esc(o.delivery)+'</div>';
    html+='<div class="et-actions">';
    if(admin && held) html+=button('admin_release',o.id,null,'primary')+button('admin_refund',o.id,null,'danger');
    if(!admin){
      if(o.state==='pending' && me!==o.creator) html+=button('accept',o.id,null,'primary');
      if(['pending','awaiting_payment'].includes(o.state)) html+=button('cancel',o.id);
      if(o.state==='awaiting_payment' && me===o.buyer) html+=button('fund',o.id,'支付 '+q.buyer_total+(unit?' '+unit:'')+' 到托管账户','primary');
      if(o.state==='funded' && me===o.seller) html+=button('deliver',o.id,null,'primary');
      if(o.state==='delivered' && me===o.buyer) html+=button('complete',o.id,null,'primary');
      if(['funded','delivered'].includes(o.state) && me===o.buyer) html+=button('refund_request',o.id);
      if(o.state==='refund_requested' && me===o.seller) html+=button('refund',o.id,null,'danger');
    }
    return html+'</div><h3>订单记录</h3>'+historyHtml(d.history,people,o);
  }
  function createBalanceRefresher(request,update) {
    var sequence=0,dead=false;
    return {refresh:async function(){var ticket=++sequence;var fresh=await request();if(!dead&&ticket===sequence)update(fresh);},destroy:function(){dead=true;sequence++;}};
  }
  function createServerClock(monotonic, wallTime) {
    monotonic=monotonic||function(){return performance.now();};
    var stamp=monotonic(),seconds=(wallTime||Date.now)()/1000;
    return {
      sync:function(time){time=Number(time);if(Number.isFinite(time)&&time>0){seconds=time;stamp=monotonic();}},
      now:function(){return seconds+(monotonic()-stamp)/1000;}
    };
  }
  function countdownText(deadline, now) {
    var seconds=Math.max(0,Math.ceil(Number(deadline)-now));
    if(!Number.isFinite(seconds)||seconds===0)return '担保周期已到期，等待系统处理';
    return '担保周期剩余'+Math.floor(seconds/86400)+'天'+Math.floor(seconds/3600%24)+'小时'+Math.floor(seconds/60%60)+'分钟'+seconds%60+'秒';
  }
  function periodHtml(o, now) {
    var base='担保周期'+esc(o.days)+'天';
    if(['completed','refunded','cancelled'].includes(o.state))return '<small class="et-period">'+base+'</small>';
    if(['refund_requested','disputed'].includes(o.state))return '<small class="et-period et-period-paused">'+base+'，自动放款已暂停。</small>';
    if(['funded','delivered'].includes(o.state)&&Number(o.deadline)>0)return '<small class="et-period et-period-countdown" data-countdown="'+esc(o.deadline)+'">'+esc(countdownText(o.deadline,now==null?Date.now()/1000:now))+'</small>';
    return '<small class="et-period">'+base+'，将在'+(o.start==='payment'?'买家付款':'卖家发货')+'后开始计算。</small>';
  }
  function createCountdownTicker(options) {
    var timer=null,dead=false,schedule=options.schedule||setInterval,cancel=options.cancel||clearInterval;
    function tick(){
      if(dead)return;
      var now=options.now();
      options.root.querySelectorAll('[data-countdown]').forEach(function(el){var text=countdownText(el.getAttribute('data-countdown'),now);if(el.textContent!==text)el.textContent=text;});
      if(options.onTick)options.onTick();
    }
    function stop(){if(timer!==null){cancel(timer);timer=null;}}
    return {start:function(){if(dead||timer!==null)return;tick();timer=schedule(tick,1000);},stop:stop,destroy:function(){stop();dead=true;}};
  }
  function balanceHtml(value, unit) {
    return '<span data-balance-value>'+esc(value==null?'登录后查看':value)+'</span>'+(value==null?'':' <span class="et-balance-unit">'+esc(unit)+'</span>');
  }
  function supportUrl(value) {
    var url=String(value||'').trim();
    if(!url||url.length>2048||/[\s\u0000-\u001f\u007f\\<>"'`]/.test(url))return '';
    return /^\/(?!\/)/.test(url)||/^https?:\/\/[^/?#]+/.test(url)?url:'';
  }
  function orderLimitMessageHtml(message, url) {
    var text=String(message||'订单数超出限额，解除订单限制请联系论坛客服。'),label='联系论坛客服',at=text.indexOf(label),safe=supportUrl(url);
    if(at<0||!safe)return esc(text);
    return esc(text.slice(0,at))+'<a class="et-support-link" href="'+esc(safe)+'" target="_blank" rel="noopener noreferrer">'+label+'</a>'+esc(text.slice(at+label.length));
  }
  function ledgerStatsHtml(rows, key, currencies, current) {
    current=current||{};
    if(!rows||!rows.length)return '0 <span class="et-stat-unit">'+esc(current.name||current.key||'')+'</span>';
    return rows.map(function(row){
      var meta=(currencies||[]).find(function(c){return c.key===row.currency;}),unit=row.currency_name||(meta&&meta.name)||(row.currency===current.key&&current.name)||row.currency;
      var decimals=Number(row.decimals==null?2:row.decimals),amount=BigInt(String(row[key]||0).replace(/\.0+$/,'')),scale=10n**BigInt(decimals),absolute=amount<0n?-amount:amount;
      var value=(amount<0n?'-':'')+String(absolute/scale)+(decimals?'.'+String(absolute%scale).padStart(decimals,'0'):'');
      return esc(value)+' <span class="et-stat-unit">'+esc(unit)+'</span>';
    }).join(' / ');
  }
  function tradeFlowHtml(config) {
    var steps=[['发起交易','填写交易约定，邀请对方确认。'],['买家付款','买家付款至托管账户。'],['卖家交付','按约定发货或交付服务。'],['确认放款','买家确认收货，款项转给卖家。']];
    var note=config.expiry==='auto'?'如订单无争议，未主动确认收货的订单也会在担保期结束时自动放款给卖家。':'担保期结束后，订单将按约定转由站长处理。';
    return '<section class="et-card et-how" aria-label="担保交易流程"><h3>担保交易流程</h3><ol class="et-flow-steps">'+steps.map(function(step,index){return '<li class="et-flow-step"><span class="et-flow-marker" aria-hidden="true">'+(index+1)+'</span><div class="et-flow-copy"><strong>'+step[0]+'</strong><p>'+step[1]+'</p></div>'+(index<3?'<span class="et-flow-arrow" aria-hidden="true"><span class="et-lucide et-lucide-arrow-down"></span></span>':'<p class="et-flow-auto"><span class="et-flow-clock et-lucide et-lucide-clock" aria-hidden="true"></span><span>'+note+'</span></p>')+'</li>';}).join('')+'</ol><div class="et-flow-refund"><strong>退款与纠纷</strong><p>申请退款时，买家可选择要求平台介入。<br>全额退款不收手续费，托管金额全部退回。</p></div></section>';
  }
  function displayDecimal(value) {
    var s=String(value==null?'':value).trim();
    if(!/^\d{1,12}(?:\.\d{1,8})?$/.test(s))return null;
    var parts=s.split('.'),fraction=parts[1]||'';
    return {units:BigInt(parts[0]+fraction),scale:10n**BigInt(fraction.length)};
  }
  function exchangeValue(amount,rate) {
    var a=displayDecimal(amount),r=displayDecimal(rate);if(!a||!r||r.units===0n)return null;
    var numerator=a.units*r.scale,denominator=a.scale*r.units,scaled=(numerator*100n+denominator/2n)/denominator;
    if(a.units>0n&&scaled===0n)return '< 0.01';
    var fraction=String(scaled%100n).padStart(2,'0').replace(/0+$/,'');
    return String(scaled/100n)+(fraction?'.'+fraction:'');
  }
  function exchangeActive(config) {var rate=displayDecimal(config.exchange_rate);return config.exchange_enabled===true&&!!String(config.exchange_currency||'').trim()&&!!rate&&rate.units>0n;}
  function amountFieldHtml(config,unit,id) {
    var active=exchangeActive(config);
    return '<div class="et-amount-field"><label for="'+esc(id)+'">商品金额</label><div class="et-amount-row'+(active?' has-exchange':'')+'"><div class="et-amount-control"><input id="'+esc(id)+'" aria-label="商品金额" name="amount" type="text" inputmode="decimal" autocomplete="off" autocorrect="off" autocapitalize="off" spellcheck="false" required placeholder="'+esc(config.min_amount)+' 至 '+esc(config.max_amount)+'"><span class="et-amount-unit">'+esc(unit)+'</span></div>'+(active?'<div class="et-exchange" aria-label="参考价值" aria-live="polite"><span>价值：</span><strong data-exchange-value>— '+esc(config.exchange_currency)+'</strong></div>':'')+'</div></div>';
  }
  function communityFieldHtml(asset,statusId) {
    return '<div class="et-community-field"><div class="et-field-caption"><label for="'+esc(statusId)+'-input">对方社区号</label><span class="et-community-help"><button type="button" class="et-help-button" aria-label="社区号在哪里" aria-describedby="'+esc(statusId)+'-help" aria-expanded="false"><span class="et-lucide et-lucide-help" aria-hidden="true"></span></button><span id="'+esc(statusId)+'-help" class="et-help-popover" role="tooltip" hidden><span class="et-help-card"><strong>社区号在哪里？</strong><span>打开对方的用户主页，在头像及统计栏下方的资料区域查看「社区号」。手机端可在「个人资料 → 基本资料」中查看。</span><img src="'+esc(asset+'images/community-number-guide.svg?v=0.1.16')+'" width="320" height="190" alt="用户主页示意：头像与统计栏下方的资料区域中，绿色框标出了社区号及其复制按钮。"></span></span></span></div><input id="'+esc(statusId)+'-input" name="community_id" type="text" maxlength="64" required autocomplete="off" placeholder="输入对方的社区号" aria-describedby="'+esc(statusId)+'" aria-invalid="false"></div>';
  }
  function createCommunityHelp(root) {
    var wrapper=root.querySelector('.et-community-help'),trigger=wrapper.querySelector('button'),panel=wrapper.querySelector('[role=tooltip]'),hovered=false,focused=false,pinned=false,suppressed=false;
    function position(){if(panel.hidden)return;panel.classList.remove('is-above');var rect=trigger.getBoundingClientRect(),box=panel.getBoundingClientRect();panel.classList.toggle('is-above',box.bottom>innerHeight-12&&rect.top>innerHeight-rect.bottom);}
    function paint(){var open=!suppressed&&(hovered||focused||pinned);panel.hidden=!open;trigger.setAttribute('aria-expanded',String(open));if(open)position();}
    function close(){hovered=false;focused=false;pinned=false;suppressed=true;paint();}
    wrapper.addEventListener('pointerenter',function(e){if(e.pointerType==='touch')return;hovered=true;suppressed=false;paint();});
    wrapper.addEventListener('pointerleave',function(){hovered=false;if(!focused)pinned=false;paint();});
    wrapper.addEventListener('focusin',function(){focused=true;suppressed=false;paint();});
    wrapper.addEventListener('focusout',function(e){if(wrapper.contains(e.relatedTarget))return;focused=false;pinned=false;suppressed=false;paint();});
    trigger.addEventListener('click',function(){pinned=!pinned;suppressed=!pinned;paint();});
    wrapper.addEventListener('keydown',function(e){if(e.key==='Escape'){e.preventDefault();e.stopPropagation();close();}});
    function outside(e){if(!wrapper.contains(e.target))close();}
    document.addEventListener('pointerdown',outside);
    window.addEventListener('resize',position);window.addEventListener('scroll',position,true);
    return {close:close,destroy:function(){close();document.removeEventListener('pointerdown',outside);window.removeEventListener('resize',position);window.removeEventListener('scroll',position,true);}};
  }
  var styledSelectId=0,openedSelect=null;
  function createStyledSelect(select) {
    var wrapper=document.createElement('div'),trigger=document.createElement('button'),value=document.createElement('span'),menu=document.createElement('div');
    var label=select.closest('label'),name=select.getAttribute('aria-label')||(label?Array.from(label.childNodes).filter(function(n){return n!==select;}).map(function(n){return n.textContent;}).join('').trim():'请选择');
    var previousFor=label&&label.getAttribute('for'),previousTab=select.getAttribute('tabindex'),previousHidden=select.getAttribute('aria-hidden'),id='et-select-'+(++styledSelectId),open=false,dead=false,active=select.selectedIndex,typed='',typedAt=0;
    wrapper.className='et-select';trigger.type='button';trigger.className='et-select-trigger';trigger.id=id;trigger.setAttribute('role','combobox');trigger.setAttribute('aria-label',name);trigger.setAttribute('aria-haspopup','listbox');trigger.setAttribute('aria-expanded','false');trigger.setAttribute('aria-controls',id+'-menu');
    value.className='et-select-value';trigger.append(value);var chevron=document.createElement('span');chevron.className='et-select-chevron et-lucide et-lucide-chevron-down';chevron.setAttribute('aria-hidden','true');trigger.append(chevron);
    select.replaceWith(wrapper);wrapper.append(select,trigger);select.classList.add('et-native-select');select.tabIndex=-1;select.setAttribute('aria-hidden','true');if(label)label.setAttribute('for',id);
    menu.className='et-root et-select-menu';menu.id=id+'-menu';menu.setAttribute('role','listbox');menu.setAttribute('aria-label',name);menu.hidden=true;document.body.append(menu);
    var items=Array.from(select.options).map(function(option,index){var item=document.createElement('div');item.className='et-select-option';item.id=id+'-option-'+index;item.setAttribute('role','option');item.setAttribute('aria-disabled',String(option.disabled));var text=document.createElement('span');text.textContent=option.text;var check=document.createElement('span');check.className='et-select-check et-lucide et-lucide-check';check.setAttribute('aria-hidden','true');item.append(text,check);item.addEventListener('pointermove',function(){if(!option.disabled)highlight(index,false);});item.addEventListener('click',function(){if(!option.disabled)commit(index);});menu.append(item);return item;});
    function sync(){if(dead)return;var chosen=select.options[select.selectedIndex];value.textContent=chosen?chosen.text:'请选择';trigger.disabled=select.disabled;items.forEach(function(item,index){item.setAttribute('aria-selected',String(index===select.selectedIndex));});}
    function highlight(index,scroll){active=index;items.forEach(function(item,i){item.classList.toggle('is-active',i===active);});trigger.setAttribute('aria-activedescendant',items[active]?items[active].id:'');var item=items[active];if(scroll&&item){if(item.offsetTop<menu.scrollTop)menu.scrollTop=item.offsetTop-6;else if(item.offsetTop+item.offsetHeight>menu.scrollTop+menu.clientHeight)menu.scrollTop=item.offsetTop+item.offsetHeight-menu.clientHeight+6;}}
    function position(){if(!open)return;var rect=trigger.getBoundingClientRect(),edge=10,spaceBelow=innerHeight-rect.bottom-16,spaceAbove=rect.top-16,above=spaceBelow<180&&spaceAbove>spaceBelow,width=Math.min(Math.max(rect.width,180),innerWidth-edge*2);menu.style.width=width+'px';menu.style.maxHeight=Math.max(40,Math.min(320,above?spaceAbove:spaceBelow))+'px';menu.style.left=Math.max(edge,Math.min(rect.left,innerWidth-width-edge))+'px';menu.style.top=(above?Math.max(edge,rect.top-menu.offsetHeight-6):rect.bottom+6)+'px';}
    function close(){if(!open)return;open=false;menu.hidden=true;wrapper.classList.remove('is-open');trigger.setAttribute('aria-expanded','false');trigger.removeAttribute('aria-activedescendant');if(openedSelect===controller)openedSelect=null;}
    function show(){if(dead||select.disabled)return;if(openedSelect&&openedSelect!==controller)openedSelect.close();open=true;openedSelect=controller;menu.hidden=false;wrapper.classList.add('is-open');trigger.setAttribute('aria-expanded','true');sync();position();highlight(select.selectedIndex,true);}
    function commit(index){var changed=select.selectedIndex!==index;select.selectedIndex=index;sync();close();trigger.focus({preventScroll:true});if(changed){select.dispatchEvent(new Event('input',{bubbles:true}));select.dispatchEvent(new Event('change',{bubbles:true}));}}
    function move(direction){var index=active;for(var step=0;step<select.options.length;step++){index=(index+direction+select.options.length)%select.options.length;if(!select.options[index].disabled){highlight(index,true);break;}}}
    function keydown(e){if(['ArrowDown','ArrowUp','Home','End','Enter',' '].includes(e.key)){e.preventDefault();if(e.key==='Enter'||e.key===' '){if(open)commit(active);else show();}else if(e.key==='Home'||e.key==='End'){if(!open)show();highlight(e.key==='Home'?0:items.length-1,true);}else{if(!open)show();else move(e.key==='ArrowDown'?1:-1);}}else if(e.key==='Escape'&&open){e.preventDefault();e.stopPropagation();close();}else if(e.key==='Tab'){if(open)commit(active);}else if(e.key.length===1&&!e.ctrlKey&&!e.altKey&&!e.metaKey){var now=Date.now();typed=now-typedAt<700?typed+e.key:e.key;typedAt=now;var index=Array.from(select.options).findIndex(function(o){return !o.disabled&&o.text.toLocaleLowerCase().startsWith(typed.toLocaleLowerCase());});if(index>=0){e.preventDefault();if(!open)show();highlight(index,true);}}}
    function outside(e){if(open&&!wrapper.contains(e.target)&&!menu.contains(e.target))close();}
    function scroll(e){if(open&&e.target!==menu)close();}
    function reset(){Promise.resolve().then(function(){if(!dead){close();sync();}});}
    trigger.addEventListener('click',function(){if(open)close();else show();});trigger.addEventListener('keydown',keydown);select.addEventListener('change',sync);document.addEventListener('pointerdown',outside);window.addEventListener('resize',position);window.addEventListener('scroll',scroll,true);var form=select.form;if(form)form.addEventListener('reset',reset);
    var controller={close:close,isOpen:function(){return open;},reposition:position,destroy:function(){dead=true;close();menu.remove();document.removeEventListener('pointerdown',outside);window.removeEventListener('resize',position);window.removeEventListener('scroll',scroll,true);select.removeEventListener('change',sync);if(form)form.removeEventListener('reset',reset);select.classList.remove('et-native-select');if(previousTab===null)select.removeAttribute('tabindex');else select.setAttribute('tabindex',previousTab);if(previousHidden===null)select.removeAttribute('aria-hidden');else select.setAttribute('aria-hidden',previousHidden);if(label){if(previousFor===null)label.removeAttribute('for');else label.setAttribute('for',previousFor);}wrapper.replaceWith(select);}};
    sync();return controller;
  }
  function enhanceSelects(root){var controls=Array.from(root.querySelectorAll('select')).map(createStyledSelect);return {close:function(){controls.forEach(function(c){c.close();});},isOpen:function(){return controls.some(function(c){return c.isOpen();});},reposition:function(){controls.forEach(function(c){c.reposition();});},destroy:function(){controls.forEach(function(c){c.destroy();});}};}
  var openOrderViews=0;
  function createOrderViewer(options) {
    var panel,body,content,footer,notice,previousFocus,locked=false,dead=false,loading=false;
    function alignSections(){if(panel&&body)panel.style.setProperty('--et-order-scrollbar',Math.max(0,body.offsetWidth-body.clientWidth)+'px');}
    function unlock(){if(locked){locked=false;openOrderViews--;if(!openOrderViews)document.documentElement.classList.remove('et-order-view-open');}}
    function allowed(){return !options.isBusy||!options.isBusy();}
    function ensure(){
      if(panel)return;
      panel=document.createElement('dialog');panel.className='et-root et-order-dialog';panel.setAttribute('aria-label','订单详情');
      panel.innerHTML='<div class="et-order-dialog-shell"><header class="et-order-dialog-bar"><strong class="et-order-dialog-title">订单详情</strong><div class="et-order-toolbar"><button type="button" class="et-btn et-order-reload" data-order-reload aria-label="刷新订单"><span class="et-order-icon et-lucide et-lucide-refresh" aria-hidden="true"></span><span class="et-order-refresh-full">刷新订单</span><span class="et-order-refresh-short" aria-hidden="true">刷新</span></button><button type="button" class="et-btn et-order-close" data-order-close aria-label="关闭订单详情" title="关闭" autofocus><span class="et-order-icon et-lucide et-lucide-x" aria-hidden="true"></span></button></div></header><div class="et-message et-order-dialog-notice" role="alert" hidden></div><div class="et-order-dialog-scroll"><div class="et-order-dialog-content"></div></div><footer class="et-order-dialog-footer" hidden></footer></div>';
      body=panel.querySelector('.et-order-dialog-scroll');content=panel.querySelector('.et-order-dialog-content');footer=panel.querySelector('footer');notice=panel.querySelector('.et-message');
      window.addEventListener('resize',alignSections);
      panel.addEventListener('click',function(e){var button=e.target.closest('button');if(!button)return;if(button.hasAttribute('data-order-close')){if(allowed())panel.close();}else if(button.hasAttribute('data-order-reload')){if(allowed()&&options.onRefresh)options.onRefresh();}else if(button.dataset.action&&allowed()&&options.onAction)options.onAction(button.dataset.action,Number(button.dataset.id));});
      panel.addEventListener('cancel',function(e){if(!allowed())e.preventDefault();});
      panel.addEventListener('close',function(){if(panel&&panel.open)return;unlock();if(dead)return;if(options.onClose)options.onClose();if(previousFocus&&previousFocus.isConnected)previousFocus.focus({preventScroll:true});});
      document.body.append(panel);
    }
    function open(){
      if(dead)return;ensure();
      if(!panel.open){previousFocus=document.activeElement;if(!locked){openOrderViews++;locked=true;document.documentElement.classList.add('et-order-view-open');}panel.showModal();body.scrollTop=0;}
    }
    return {
      isOpen:function(){return !!(panel&&panel.open);},
      loading:function(){open();if(dead)return;loading=true;notice.hidden=true;content.innerHTML='<p class="et-order-loading" role="status">正在读取订单…</p>';footer.replaceChildren();footer.hidden=true;body.scrollTop=0;alignSections();},
      render:function(html,keepPosition){
        open();if(dead)return;loading=false;var position=keepPosition?body.scrollTop:0;notice.hidden=true;content.innerHTML=html;
        var actions=content.querySelector('.et-actions');footer.replaceChildren();footer.hidden=!actions||!actions.children.length;if(actions&&actions.children.length)footer.append(actions);body.scrollTop=position;alignSections();
      },
      error:function(error){if(dead)return;open();if(loading){content.innerHTML='<p class="et-empty">订单暂时无法显示，请刷新重试。</p>';loading=false;}notice.textContent=error.message||String(error);notice.hidden=false;alignSections();},
      close:function(){if(panel&&panel.open)panel.close();},
      destroy:function(){dead=true;window.removeEventListener('resize',alignSections);if(panel){panel.remove();panel=null;}unlock();}
    };
  }
  function orderRowHtml(o, me, fallbackCurrency, now) {
    var unit=o.currency_name||fallbackCurrency||o.currency||'';
    return '<button type="button" class="et-row" data-open="'+esc(o.id)+'"><div><small class="et-row-meta"><span class="et-order-number">订单编号 '+esc(o.order_no||'编号待同步')+'</span><span>'+ (o.buyer===me?'我是买家':'我是卖家')+'</span></small><strong>'+esc(o.title)+'</strong>'+periodHtml(o,now)+'</div><div><b>'+esc(o.quote.principal)+' <span class="et-unit">'+esc(unit)+'</span></b><span class="et-status et-'+esc(o.state)+'">'+esc(statusLabel(o,me,false))+'</span></div></button>';
  }
  function mount(env) {
    var root=env.root, data, currentId=0, page=1, state='all', busy=false, quoteSequence=0, requestKey=newKey(), destroyed=false, dialog, lookup, pickers,communityHelp,refreshTask=null;
    var statusId='et-counterparty-'+requestKey, panelFrame=0;
    var clock=createServerClock(),listSequence=0,listBusy=false,lastListSync=performance.now(),active=true,detailSequence=0,currencyNames=Object.create(null);
    var viewer=createOrderViewer({isBusy:function(){return busy;},onAction:confirmAction,onRefresh:function(){show(currentId,true).catch(error);},onClose:function(){detailSequence++;var row=root.querySelector('[data-open="'+currentId+'"]')||root.querySelector('[data-refresh]');currentId=0;if(row)row.focus({preventScroll:true});}});
    var ticker=createCountdownTicker({root:root,now:clock.now,onTick:function(){
      if(data&&data.user_id&&!busy&&!dialog&&!viewer.isOpen()&&(!pickers||!pickers.isOpen())&&!listBusy&&performance.now()-lastListSync>=60000){lastListSync=performance.now();list().catch(function(){});}
    }});
    var balanceRefresher=createBalanceRefresher(function(){return api('init');},function(fresh){data.balance=fresh.balance;root.querySelector('.et-balance strong').innerHTML=balanceHtml(fresh.balance,fresh.currency.name);});
    function refreshOrders(){
      if(refreshTask)return refreshTask;
      var trigger=root.querySelector('[data-refresh]');if(trigger){trigger.disabled=true;trigger.textContent='刷新中…';trigger.setAttribute('aria-busy','true');}
      refreshTask=Promise.allSettled([list(),balanceRefresher.refresh(),currentId?show(currentId,true):Promise.resolve()]).then(function(results){var failed=results.find(function(r){return r.status==='rejected';});if(failed)throw failed.reason;}).finally(function(){refreshTask=null;if(!destroyed&&trigger){trigger.disabled=false;trigger.textContent='刷新';trigger.removeAttribute('aria-busy');}});
      return refreshTask;
    }
    function visibility(){if(!active||document.hidden)ticker.stop();else if(data&&data.user_id)ticker.start();}
    function sizeOrderPanel(){
      panelFrame=0;if(destroyed)return;
      var column=root.querySelector('.et-orders-column'),layout=root.querySelector('.et-layout');
      if(!column||!layout)return;
      var style=getComputedStyle(column);
      if(style.position!=='sticky'){root.style.removeProperty('--et-orders-height');return;}
      var top=parseFloat(style.top)||88;
      var available=Math.max(160,Math.floor(Math.min(window.innerHeight-24,layout.getBoundingClientRect().bottom)-top));
      root.style.setProperty('--et-orders-height',available+'px');
    }
    function queuePanelSize(){if(!destroyed&&!panelFrame)panelFrame=requestAnimationFrame(sizeOrderPanel);}
    function api(a,p) { return env.api(a,p||{}).then(function(r){if(!r||r.code!==1)throw new Error((r&&r.msg)||'请求失败');if(r.data&&r.data.server_time)clock.sync(r.data.server_time);return r.data;}); }
    function error(e) { if(destroyed)return;if(viewer.isOpen()){viewer.error(e);return;}var box=root.querySelector('.et-message');if(box){box.textContent=e.message||String(e);box.hidden=false;box.scrollIntoView({block:'nearest'});} }
    function clearError(){var box=root.querySelector('.et-message');if(box){box.hidden=true;box.textContent='';}}
    function newKey(){return crypto.randomUUID();}
    function render() {
      var c=data.config; if(data.currency.available===false)c.enabled=false;
      root.innerHTML='<div class="et-shell"><header class="et-hero"><div class="et-mark" aria-hidden="true"><img src="'+esc((env.asset||'')+'icons/shield-check.svg?v=0.1.16')+'" alt=""></div><div class="et-hero-copy"><h1>担保交易</h1><p>买家付款后由论坛托管，确认收货后再放款给卖家。</p></div><div class="et-balance"><small>我的可用余额</small><strong>'+balanceHtml(data.balance,data.currency.name)+'</strong></div></header><div class="et-message" role="alert" hidden></div><div class="et-layout"><div class="et-orders-column"><section class="et-card et-orders-card"><div class="et-card-title"><h2>我的交易</h2><button type="button" class="et-link" data-refresh>刷新</button></div><div class="et-filters"><select aria-label="筛选交易状态" data-filter>'+Object.keys(scopes).map(function(s){return '<option value="'+s+'">'+scopes[s]+'</option>';}).join('')+'</select><span class="et-count"></span></div><div class="et-list">正在加载…</div><div class="et-pagination"><button type="button" class="et-btn" data-prev>上一页</button><span data-page>1</span><button type="button" class="et-btn" data-next>下一页</button></div></section></div><div class="et-create-column"><details class="et-card et-create-card"><summary class="et-create-disclosure" aria-label="发起交易"><h2>发起担保交易</h2><span class="et-create-disclosure-action"><span data-create-label>发起交易</span><span class="et-create-chevron et-lucide et-lucide-chevron-down" aria-hidden="true"></span></span></summary><div class="et-create-content">'+(c.enabled?'':'<p class="et-notice">新交易暂未开放，已有订单仍可处理。</p>')+'<form class="et-create" autocomplete="off"><label>我的身份<select name="role"><option value="buyer">我是买家</option><option value="seller">我是卖家</option></select></label>'+communityFieldHtml(env.asset||'',statusId)+'<div id="'+statusId+'" class="et-counterparty-status" role="status" aria-live="polite" hidden></div><label>商品名称<input name="title" maxlength="100" required placeholder="'+esc(c.title_placeholder==null?'例如：二手相机 / 设计服务':c.title_placeholder)+'"></label><label>商品描述及交易约定<textarea name="description" rows="4" maxlength="5000" required placeholder="说明商品、数量、交付方式、交付期限、验收标准及售后约定"></textarea></label>'+amountFieldHtml(c,data.currency.name,statusId+'-amount')+'<label>担保周期<select name="days">'+c.tiers.map(function(t){return '<option value="'+t.days+'">'+t.days+' 天 · 手续费 '+rate(t.rate_bps)+'%</option>';}).join('')+'</select></label><label>手续费承担<select name="fee_mode"><option value="self">我承担</option><option value="other">对方承担</option><option value="split" selected>双方各自承担</option></select></label><div class="et-quote">填写金额后查看费用明细</div><p class="et-note">周期从'+(c.start==='payment'?'买家付款':'卖家交付')+'后开始。'+(c.expiry==='auto'?'到期无争议自动放款；未交付则退款。':'到期转站长人工处理。')+' 退款申请或争议会冻结自动放款。</p><label class="et-check"><input type="checkbox" name="ack" required>我已核对交易约定和费用，等待对方确认后付款</label><button class="et-btn primary et-submit" '+'disabled'+'>'+(data.user_id?'创建交易，邀请对方确认':'请先登录后发起交易')+'</button></form></div></details>'+tradeFlowHtml(c)+'</div></div></div>';
      lookup=createCommunityLookup(function(value){return api('counterparty',{community_id:value}).then(function(d){return d.person;});},function(state){
        if(destroyed)return;
        var input=root.querySelector('[name=community_id]'),hint=root.querySelector('.et-counterparty-status');
        input.setAttribute('aria-invalid',state.status==='error'?'true':'false');
        hint.className='et-counterparty-status et-is-'+state.status;
        hint.hidden=state.status==='empty';
        hint.innerHTML=state.status==='found'?personHtml(state.person,'交易对方'):esc(state.message);
        updateSubmit();if(pickers)pickers.reposition();
      });
      communityHelp=createCommunityHelp(root);
      var disclosure=root.querySelector('.et-create-card');
      disclosure.addEventListener('toggle',function(){if(destroyed)return;var open=disclosure.open;disclosure.querySelector('[data-create-label]').textContent=open?'收起':'发起交易';disclosure.querySelector('summary').setAttribute('aria-label',open?'收起创建表单':'发起交易');if(!open){if(pickers)pickers.close();if(communityHelp)communityHelp.close();}queuePanelSize();});
      root.querySelector('[name=community_id]').addEventListener('blur',function(e){lookup.update(e.target.value,true);});
      root.querySelector('.et-create').addEventListener('submit',create);
      root.querySelector('.et-create').addEventListener('input',function(e){if(e.target.name==='community_id')lookup.update(e.target.value);if(e.target.name==='amount')updateExchange();if(['amount','days','fee_mode','role'].includes(e.target.name))updateQuote();});
      root.querySelector('[data-filter]').addEventListener('change',function(e){state=e.target.value;page=1;list(true).catch(error);});
      pickers=enhanceSelects(root);
      return list().then(queuePanelSize);
    }
    function updateSubmit(){var btn=root.querySelector('.et-submit');if(btn)btn.disabled=busy||!data.config.enabled||!data.user_id||!lookup||lookup.state().status!=='found';}
    function fields(){
      var f=new FormData(root.querySelector('.et-create')),p=Object.fromEntries(f);
      p.fee_mode=absoluteFeeMode(p.fee_mode,p.role);
      p.community_id=String(p.community_id||'').trim();
      p.counterparty_user_id=lookup&&lookup.state().person?String(lookup.state().person.user_id):'';
      p.revision=String(data.config.revision);p.request_key=requestKey;return p;
    }
    function updateExchange(){var target=root.querySelector('[data-exchange-value]');if(target){var value=exchangeValue(root.querySelector('[name=amount]').value,data.config.exchange_rate);target.textContent=(value===null?'—':value)+' '+data.config.exchange_currency;}}
    async function updateQuote(){
      var seq=++quoteSequence;
      try{var p=fields();if(!String(p.amount||'').trim()){root.querySelector('.et-quote').textContent='填写金额后查看费用明细';return;}var d=await api('quote',p);if(seq===quoteSequence&&!destroyed){root.querySelector('.et-quote').innerHTML=fee(d.quote);if(pickers)pickers.reposition();}}
      catch(e){if(seq===quoteSequence&&!destroyed)root.querySelector('.et-quote').textContent=e.message;}
    }
    function showOrderLimit(message){
      if(pickers)pickers.close();
      dialog=document.createElement('dialog');dialog.className='et-dialog et-limit-dialog';
      dialog.innerHTML='<form method="dialog"><h2>订单数超出限额</h2><p>'+orderLimitMessageHtml(message,data.config.support_url)+'</p><div class="et-actions"><button class="et-btn primary" value="ok" autofocus>知道了</button></div></form>';
      document.body.append(dialog);dialog.showModal();
      dialog.addEventListener('close',function(){var closed=dialog;dialog=null;if(closed)closed.remove();},{once:true});
    }
    async function create(e){
      e.preventDefault();if(busy)return;clearError();
      var p=fields(),identity=lookup.state();
      if(identity.status!=='found'||identity.value!==p.community_id){
        await lookup.update(p.community_id,true);
        root.querySelector('[name=community_id]').focus();return;
      }
      busy=true;updateSubmit();
      try {
        var d=await api('create',p);requestKey=newKey();quoteSequence++;
        root.querySelector('.et-create').reset();lookup.update('',true);updateExchange();
        root.querySelector('.et-quote').textContent='填写金额后查看费用明细';
        await list();await show(d.order.id);
      }catch(e){if(e.message&&e.message.includes('订单数超出限额'))showOrderLimit(e.message);else error(e);}finally{busy=false;updateSubmit();}
    }
    async function list(reset){
      if(!data.user_id){root.querySelector('.et-list').textContent='登录后可查看和发起担保交易。';return;}
      var sequence=++listSequence;listBusy=true;
      try{
        var d=await api('list',{page:String(page),scope:state});
        if(destroyed||sequence!==listSequence)return;
        var el=root.querySelector('.et-list'),position=reset?0:el.scrollTop;
        el.innerHTML=d.items.length?d.items.map(function(o){if(o.currency_name)currencyNames[o.currency]=o.currency_name;return orderRowHtml(o,data.user_id,data.currency.name,clock.now());}).join(''):'<div class="et-empty">暂无符合条件的交易<br><small>可切换筛选查看其他交易。</small></div>';
        el.scrollTop=position;
        root.querySelector('.et-count').textContent='共 '+d.total+' 笔';
        root.querySelector('[data-page]').textContent=page;
        root.querySelector('[data-prev]').disabled=page===1;
        root.querySelector('[data-next]').disabled=page*20>=d.total;
        lastListSync=performance.now();visibility();queuePanelSize();
      }finally{if(sequence===listSequence)listBusy=false;}
    }
    async function show(id,keepPosition){
      if(!id||destroyed)return;if(pickers)pickers.close();var sequence=++detailSequence;currentId=id;
      if(!keepPosition||!viewer.isOpen())viewer.loading();
      try{var d=await api('detail',{id:String(id)});if(destroyed||sequence!==detailSequence||!viewer.isOpen())return;d.order.currency_name=currencyNames[d.order.currency]||(d.order.currency===data.config.currency?data.currency.name:d.order.currency);viewer.render(detailHtml(d,data.user_id,false),keepPosition);}
      catch(e){if(!destroyed&&sequence===detailSequence&&viewer.isOpen())viewer.error(e);}
    }
    function confirmAction(action,id){
      var notes=['deliver','refund_request','dispute'].includes(action), title=actionLabels[action];
      dialog=document.createElement('dialog');dialog.className='et-dialog';
      dialog.innerHTML='<form method="dialog"><h2>'+esc(title)+'</h2><p>'+({fund:'将从你的余额扣除本订单显示的买家应付总额，资金进入论坛托管。',complete:'确认收到约定商品后，系统将向卖家放款。',refund:'将向买家退回全部托管金额，论坛不收手续费。',accept:'确认后，订单详情、金额、周期、费用将锁定。',cancel:'订单尚未付款，可直接取消本次交易。'}[action]||'请完整填写说明，双方和站长均可在订单记录中查看。')+'</p>'+(notes?'<label>'+(action==='deliver'?'交付内容、物流单号或凭据说明':'理由与证据说明')+'<textarea name="note" rows="5" maxlength="5000" required></textarea></label>':'')+(action==='refund_request'?'<label class="et-switch-row"><span class="et-switch-copy"><strong>要求平台介入</strong><small>由平台处理本次退款争议</small></span><input type="checkbox" name="platform" role="switch" aria-label="要求平台介入"><span class="et-switch-track" aria-hidden="true"></span></label>':'')+'<div class="et-actions"><button class="et-btn" value="cancel" formnovalidate>返回</button><button class="et-btn primary" value="ok">'+esc(action==='refund_request'?'提交退款申请':action==='deliver'?'确认发货':/^确认/.test(title)?title:'确认'+title)+'</button></div></form>';
      document.body.append(dialog);dialog.showModal();
      dialog.addEventListener('close',async function(){var selected=dialog.returnValue,note=dialog.querySelector('textarea'),msg=note?note.value:'',platform=dialog.querySelector('[name=platform]'),escalate=platform&&platform.checked;dialog.remove();dialog=null;if(selected!=='ok'||busy||destroyed)return;busy=true;clearError();try{var params={id:String(id),note:msg};if(action==='refund_request')params.platform=escalate?'1':'0';await api(action,params);await Promise.all([list(),show(id)]);await balanceRefresher.refresh();}catch(e){error(e);}finally{busy=false;}} ,{once:true});
    }
    function click(e){var b=e.target.closest('button');if(!b||busy)return;if(b.dataset.open)show(Number(b.dataset.open)).catch(error);else if(b.dataset.action)confirmAction(b.dataset.action,Number(b.dataset.id));else if(b.hasAttribute('data-refresh')){clearError();refreshOrders().catch(error);}else if(b.hasAttribute('data-prev')){page--;list(true).catch(error);}else if(b.hasAttribute('data-next')){page++;list(true).catch(error);}}
    root.addEventListener('click',click);
    window.addEventListener('scroll',queuePanelSize,{passive:true});
    window.addEventListener('resize',queuePanelSize);
    document.addEventListener('visibilitychange',visibility);
    var ready=api('init').then(function(d){data=d;return render();}).catch(function(e){root.innerHTML='<div class="et-card et-message">'+esc(e.message)+'</div>';});
    return {
      ready:ready,
      refresh:function(){active=true;if(data){if(lookup)lookup.update(root.querySelector('[name=community_id]').value);return refreshOrders().catch(error);}},
      leave:function(){active=false;ticker.stop();if(communityHelp)communityHelp.close();if(pickers)pickers.close();if(lookup)lookup.cancel();if(dialog){dialog.returnValue='cancel';dialog.close();}viewer.close();},
      destroy:function(){destroyed=true;balanceRefresher.destroy();if(communityHelp)communityHelp.destroy();quoteSequence++;detailSequence++;if(pickers)pickers.destroy();viewer.destroy();ticker.destroy();document.removeEventListener('visibilitychange',visibility);if(panelFrame)cancelAnimationFrame(panelFrame);window.removeEventListener('scroll',queuePanelSize);window.removeEventListener('resize',queuePanelSize);if(lookup)lookup.destroy();root.removeEventListener('click',click);if(dialog){dialog.returnValue='cancel';dialog.close();}}
    };
  }
  window.EscrowTrade={createBalanceRefresher:createBalanceRefresher,historyHtml:historyHtml,exchangeValue:exchangeValue,exchangeActive:exchangeActive,amountFieldHtml:amountFieldHtml,communityFieldHtml:communityFieldHtml,mount:mount,escape:esc,date:date,labels:labels,absoluteFeeMode:absoluteFeeMode,feeModeLabel:feeModeLabel,statusLabel:statusLabel,remainderNote:remainderNote,scopes:scopes,detailHtml:detailHtml,rate:rate,orderRowHtml:orderRowHtml,periodHtml:periodHtml,countdownText:countdownText,createServerClock:createServerClock,createCountdownTicker:createCountdownTicker,balanceHtml:balanceHtml,supportUrl:supportUrl,orderLimitMessageHtml:orderLimitMessageHtml,ledgerStatsHtml:ledgerStatsHtml,createOrderViewer:createOrderViewer,personHtml:personHtml,createCommunityLookup:createCommunityLookup};
  if(window.module && window.module.id==='lightsns-escrow' && !window.AdminX){
    LS.header();var root=document.createElement('div');root.className='et-root';document.body.append(root);
    mount({root:root,asset:window.module.asset_base,api:function(a,p){return LS.request(window.module.action_base+a,p,{api_type:'full'});}}).ready.then(function(){LS.footer();});
  }
}());

