#!/bin/sh
if [ "$*" != '-c null -f 315M -F json -M time:unix:usec -M level -M protocol -T 2 -R 110' ]; then
    exit 2
fi
printf '%s\n' '{"time":"1730000010.012345","model":"Toyota","type":"TPMS","id":"a1b2c3d4","pressure_PSI":32.0,"temperature_C":20,"protocol":110,"rssi":-9.2}'
