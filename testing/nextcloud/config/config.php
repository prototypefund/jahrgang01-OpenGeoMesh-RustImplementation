<?php
$CONFIG = array (
  'htaccess.RewriteBase' => '/',
  'memcache.local' => '\\OC\\Memcache\\APCu',
  'apps_paths' => 
  array (
    0 => 
    array (
      'path' => '/var/www/html/apps',
      'url' => '/apps',
      'writable' => false,
    ),
    1 => 
    array (
      'path' => '/var/www/html/custom_apps',
      'url' => '/custom_apps',
      'writable' => true,
    ),
  ),
  'upgrade.disable-web' => true,
  'instanceid' => 'ocv94firahb1',
  'passwordsalt' => 'jOr8Y4g0oqzSp3+nVoXpSZmea5/upk',
  'secret' => '6qVEYO/eyKIOsauN54Mlwa7eHf/8fjlql6BbKnN7Me8TcZEQ',
  'trusted_domains' => 
  array (
    0 => 'localhost:8080',
  ),
  'datadirectory' => '/var/www/html/data',
  'dbtype' => 'sqlite3',
  'version' => '31.0.6.2',
  'overwrite.cli.url' => 'http://localhost:8080',
  'installed' => true,
  'allow_local_remote_servers' => true,
  'debug' => true,
  'loglevel' => 0,
);
