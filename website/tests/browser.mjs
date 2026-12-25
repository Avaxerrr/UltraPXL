import {chromium} from 'playwright';
import AxeBuilder from '@axe-core/playwright';
import assert from 'node:assert/strict';
const url = process.env.PREVIEW_URL || 'http://127.0.0.1:4321/UltraPXL/';
const browser = await chromium.launch({channel: process.env.BROWSER_CHANNEL || (process.platform === 'win32' ? 'msedge' : undefined)});
try {
  for (const [width,height] of [[1440,980],[1280,720],[768,1024],[390,844],[320,640]]) {
    const context = await browser.newContext({viewport:{width,height}, reducedMotion:'reduce'});
    const page = await context.newPage();
    page.setDefaultTimeout(4000);
    const errors = [];
    page.on('pageerror', e => errors.push(e.message));
    page.on('response', r => { if (!r.ok()) errors.push(r.url()); });
    const response = await page.goto(url, {timeout: 30000});
    if (response) assert.equal(response.status(), 200);
    await page.evaluate(() => document.fonts.ready);
    const fits = async () => assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth), width);
    await fits();
    await page.screenshot({path:'test-results/'+width+'.png',fullPage:true});
    if (width === 390 || width === 1440) {
      const {violations} = await new AxeBuilder({page}).withTags(['wcag2a','wcag2aa','wcag21a','wcag21aa']).analyze();
      assert.deepEqual(violations.map(v=>[v.id,v.nodes.map(n=>[n.target,n.failureSummary])]),[]);
    }
    if(width <= 760){
      await page.locator('.menu').click();
      await page.keyboard.press('Escape');
      assert.equal(await page.locator('nav').isVisible(),false);
      await page.locator('.menu').click();
    }
    await page.locator('nav a').first().click();
    assert.ok(page.url().endsWith('#features'));
    const tabs = page.getByRole('tab');
    await tabs.first().focus();
    for (let i=0;i<4;i++){
      if(i) await page.keyboard.press('ArrowRight');
      assert.equal(await tabs.nth(i).getAttribute('aria-selected'),'true');
      const panel = page.getByRole('tabpanel');
      assert.equal(await panel.count(),1);
      await panel.locator('img').evaluateAll(imgs=>Promise.all(imgs.map(img=>img.decode())));
      await fits();
    }
    await page.getByRole('slider').press('End');
    assert.equal(await page.locator('.compare').evaluate(el=>el.style.getPropertyValue('--pos')),'100%');
    await page.getByRole('slider').press('Home');
    await page.locator('.panel:visible .enlarge').click();
    await page.getByRole('dialog').waitFor();
    await page.getByRole('slider').press('ArrowRight');
    await page.getByRole('button',{name:'Close preview'}).click();
    await page.locator('.panel:visible .shot').waitFor();
    await tabs.first().click();
    await page.locator('summary').first().click();
    await page.locator('details[open] p').waitFor();
    assert.equal(await page.locator('a[href*="/releases/download/"]').count(),4);
    assert.deepEqual(errors,[]);
    console.log(width, 'passed');
    await context.close();
  }
} finally { await browser.close(); }
