// «Поделиться» сразу на ПК: Android ищет список таких целей в описании главного окна (сам список — modules/nyx-widget, res/xml/nyx_share.xml)
const { AndroidConfig, withAndroidManifest } = require('expo/config-plugins');

module.exports = (config) => withAndroidManifest(config, (c) => {
  const main = AndroidConfig.Manifest.getMainActivityOrThrow(c.modResults), name = 'android.app.shortcuts';
  main['meta-data'] = [...(main['meta-data'] || []).filter((m) => m.$['android:name'] !== name),
    { $: { 'android:name': name, 'android:resource': '@xml/nyx_share' } }];
  return c;
});
