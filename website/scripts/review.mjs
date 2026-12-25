import {readFileSync, writeFileSync} from 'node:fs';
import config from '../astro.config.mjs';

// A local review copy outside the deployed tree. Embedded resources also work from file://.
const prefix = config.base.replace(/\/?$/, '/');
const read = name => readFileSync('dist/' + name);
const inline = (name, type) => 'data:' + type + ';base64,' + read(name).toString('base64');
const html = read('index.html').toString()
  .replaceAll('href="' + prefix + '"', 'href="#main"')
  .replaceAll('="' + prefix, '="')
  .replace(/<link rel="stylesheet" href="([^"]+)">/g, (_, name) => {
    const css = read(name).toString().replaceAll('url(' + prefix, 'url(').replace(/url\(([^)]+\.woff2)\)/g,
      (_, font) => 'url(' + inline(font, 'font/woff2') + ')');
    return '<style>' + css + '</style>';
  })
  .replace(/(src|href)="([a-z]+\.(webp|png))"/g,
    (_, attr, name, ext) => attr + '="' + inline(name, 'image/' + ext) + '"')
  .replace('href="credits.txt"', 'href="public/credits.txt"');
writeFileSync('Review.html', html);
