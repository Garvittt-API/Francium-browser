import base64, gzip, sys
level, title, path = sys.argv[1], sys.argv[2], sys.argv[3]
data = base64.b64encode(gzip.compress(open(path, 'rb').read(), 9)).decode()
for i in range(min(10, (len(data) + 3899) // 3900)):
    print(f"::{level} title={title}-{i:02d}::{data[i*3900:(i+1)*3900]}")
