import base64, gzip, sys
level, title, path = sys.argv[1], sys.argv[2], sys.argv[3]
data = base64.b64encode(gzip.compress(open(path, 'rb').read(), 9)).decode()
size = 3900
for index in range(min(10, (len(data) + size - 1) // size)):
    print(f"::{level} title={title}-{index:02d}::{data[index*size:(index+1)*size]}")
