import '@fontsource-variable/instrument-sans';
import { mount } from 'svelte';
import App from './App.svelte';
import './app.css';

if (localStorage.theme) document.documentElement.dataset.theme = localStorage.theme;
mount(App, { target: document.getElementById('app')! });
