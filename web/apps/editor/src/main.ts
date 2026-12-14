import { mount } from 'svelte';
import App from './App.svelte';
import { theme } from './lib/theme.svelte';
import './app.css';

// Apply the theme before the first paint so there is no flash of the wrong one.
theme.init();

const target = document.getElementById('app');
if (!target) throw new Error('Missing #app element');
mount(App, { target });
