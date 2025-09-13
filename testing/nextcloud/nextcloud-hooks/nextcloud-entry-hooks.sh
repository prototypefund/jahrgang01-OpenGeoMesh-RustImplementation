./occ config:system:set "allow_local_remote_servers" --value "true"
./occ config:system:set "sharing.federation.allowSelfSignedCertificates" --value "true"
#/usr/sbin/update-ca-certificates
#chmod a+r /usr/local/share/ca-certificates/root.crt
