import { createApp } from 'vue';
import App from './App.vue';
import { restoreSession } from './stores/session';
import { vFocusTrap } from './utils/dialogFocus';
import './styles/main.css';
import './styles/inventory.css';
import './styles/asset.css';
import './styles/settings.css';
import './styles/user.css';
import './styles/tag.css';
import './styles/order.css';
import './styles/distribution.css';
import './styles/decoration.css';
import './styles/marketing.css';
import './styles/analytics.css';
import './styles/platform.css';

restoreSession().finally(() => {
  createApp(App).directive('focus-trap', vFocusTrap).mount('#app');
});
