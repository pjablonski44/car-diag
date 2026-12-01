#!/bin/sh
if [ "$*" = '-V' ]; then
    exit 0
fi
if [ "$*" != '-c null -f 315M -F json -M time:unix:usec -M level -M protocol -T 2 -R 110' ] &&
   [ "$*" != '-c null -f 433.92M -F json -M time:unix:usec -M level -M protocol -T 30' ]; then
    exit 2
fi
printf '%s\n' '{"time":"1730000010.012345","model":"Toyota","type":"TPMS","id":"a1b2c3d4","pressure_PSI":32.0,"temperature_C":20,"protocol":110,"rssi":-9.2}'
if [ "$2 $4" = 'null 433.92M' ]; then
    exec sleep 30
fi
