import { defineConfig } from 'vite';

export default defineConfig({
  root: 'host',
  base: './',
  build: {
    outDir: '../dist/host', emptyOutDir: true, target: 'es2022',
    rolldownOptions: {
      // renderer.html: program/preview/web pages. editor.html: the private editor page (ADR 0145 §11).
      input: { renderer: 'host/renderer.html', editor: 'host/editor.html' },
      output: { entryFileNames: (chunk) => chunk.name === 'editor' ? 'editor.js' : 'ograf-host.js', chunkFileNames: '[name]-[hash].js' },
    },
  },
});
