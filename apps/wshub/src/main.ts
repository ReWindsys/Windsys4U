import './styles.css';
import { mountAboutView } from './views/AboutView';

const app = document.getElementById('app')!;
mountAboutView(app).catch(console.error);
