LS.page.registerModule({
  css:'module.css',
  init:function(page){
    var self=this;page.el.innerHTML='<div class="et-card">正在加载担保交易…</div>';
    return LS.utils.loadJS(self.__moduleCdnUrl+'/module.js?v='+encodeURIComponent(self.__moduleVersion||'0')).then(function(){
      page.el.classList.add('et-root','et-mobile');
      page._escrow=window.EscrowTrade.mount({root:page.el,asset:self.__moduleCdnUrl+'/',api:function(a,p){return self.api(a,p);}});
      return page._escrow.ready;
    });
  },
  onShow:function(page){if(page._escrow)page._escrow.refresh();},
  onHide:function(page){if(page._escrow)page._escrow.leave();},
  onDestroy:function(page){if(page._escrow)page._escrow.destroy();page._escrow=null;}
});
