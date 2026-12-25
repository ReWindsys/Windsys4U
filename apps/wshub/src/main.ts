import './styles.css';
import { mountAboutView } from './views/AboutView';
import { mountDeployingView } from './views/DeployingView';

const app = document.getElementById('app')!;
if (window.location.hash === '#/deploying') {
  mountDeployingView(app).catch(console.error);
} else {
  mountAboutView(app).catch(console.error);
}
