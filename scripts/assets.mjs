// Only local, licensed resources are included in the desktop bundle.
import { copyFileSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';
const dist = 'ui/dist';
mkdirSync(join(dist, 'icons'), {recursive: true});
for (const [family, subset, name] of [
  ['noto-sans-arabic', 'arabic', 'arabic'],
  ['dm-sans', 'latin', 'latin']
]) {
  const source = join('node_modules', '@fontsource-variable', family);
  copyFileSync(join(source, 'files', `${family}-${subset}-wght-normal.woff2`), join(dist, name+'.woff2'));
  copyFileSync(join(source, 'LICENSE'), join(dist, name+'-license.txt'));
}
const icons = `
  activity alarm-clock archive arrow-down arrow-down-left arrow-left arrow-left-right
  arrow-right arrow-up arrow-up-right badge-check banknote barcode bell book-open boxes
  calendar calendar-days camera chart-column chart-no-axes-combined check chevron-down
  chevron-left chevron-right chevrons-up-down circle-check circle-dollar-sign circle-help
  circle-minus circle-plus circle-x clock clock-3 cloud-off coffee coins columns-2 contact
  copy credit-card database database-backup delete download ellipsis ellipsis-vertical
  eye eye-off file-down file-text filter folder folder-open globe grip-horizontal
  history house image image-plus info key-round keyboard languages layers layout-dashboard
  layout-grid list lock lock-keyhole log-in log-out menu merge minus monitor moon more-horizontal
  move move-right package package-open package-plus palette pause pencil percent phone
  plus printer qr-code receipt receipt-text refresh-cw repeat rotate-ccw save scale scan
  scan-barcode search settings settings-2 shield shield-check shopping-bag shopping-basket
  shopping-cart sliders-horizontal split star store sun table-2 table-properties tag
  tags ticket timer trash-2 triangle-alert unlock upload user user-check user-plus user-round
  users users-round utensils wallet wallet-cards x zap hard-drive maximize-2 minimize-2
  panel-left pin map-pin clipboard-list clipboard-check calculator contact-round send
`.trim().split(/\s+/);
for (const name of icons) {
  copyFileSync(join('node_modules/lucide-static/icons', name+'.svg'), join(dist,'icons',name+'.svg'));
}
copyFileSync('node_modules/lucide-static/LICENSE', join(dist,'icons-license.txt'));
