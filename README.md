# MystikoNX
Switch servers for the Mystiko network (better README coming soon)

`account` - BaaS, Nintendo Account APIs, Ryujinx APIs, etc

`dauth` - device authentication (usually sends ciphertext the device will decrypt and use, we dont have the private key so stubbed)

`scsi` - save data backup, not currently functional

## Running

you can use the following docker images:
- `git.spbr.net/mystiko-dev/mystiko-nx/account:<commit>`
- `git.spbr.net/mystiko-dev/mystiko-nx/dauth:<commit>`
- `git.spbr.net/mystiko-dev/mystiko-nx/scsi:<commit>`
todo: write more docs later