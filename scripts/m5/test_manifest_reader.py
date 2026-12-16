"""Acceptance-only reader controls; local HTTP/unit data never qualifies pixels."""
import http.client,io,json,os,tempfile,threading,unittest,urllib.error,urllib.request,warnings
from contextlib import contextmanager
from email.message import Message
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from typing import Any
from pathlib import Path
from unittest.mock import Mock,patch
from api_author import Client
import receiver_adapter as m

HASH='a'*64
URL='/library/'+HASH+'/manifest.ograf.json'

class Response(io.BytesIO):
    def __init__(self,data=b'{}',url=None,status=200):
        super().__init__(data);self.url=url;self.status=status;self.headers={'Content-Type':'application/json'};self.read_sizes=[]
    def geturl(self):return self.url
    def read(self,size:int|None=-1):self.read_sizes.append(size);return super().read(size)

@contextmanager
def http_source():
    hits=[]
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            hits.append(self.path)
            code=int(self.path.split('/')[1]) if self.path[1:4].isdigit() else 200
            self.send_response(code)
            if code!=200:self.send_header('Location','/landed')
            self.end_headers();self.wfile.write(b'{}')
        def log_message(self,format,*args):pass
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler)
    thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start()
    try:yield 'http://127.0.0.1:'+str(server.server_port),hits
    finally:server.shutdown();server.server_close();thread.join()

class ManifestReaderTests(unittest.TestCase):
    def reader(self,origin='http://127.0.0.1:1',urls=None):
        self.client=Client(2,'unit-only')
        return m._manifest_reader(origin,self.client.token,{URL} if urls is None else urls)

    def test_exact_bound_origin_header_timeout_and_limit(self):
        origin='http://127.0.0.1:1';response=Response(b'{"id":"unit"}',origin+URL)
        opener=Mock();opener.open.return_value=response
        with patch('urllib.request.build_opener',return_value=opener):reader=self.reader(origin)
        self.assertEqual(reader(URL),{'id':'unit'})
        request=opener.open.call_args.args[0]
        self.assertEqual(request.full_url,origin+URL)
        self.assertNotEqual(request.full_url,self.client.origin+URL)
        self.assertEqual(request.get_header('X-noplayout-token'),self.client.token)
        self.assertEqual(opener.open.call_args.kwargs,{'timeout':90})
        self.assertEqual(response.read_sizes,[4*1024*1024+1])

    def test_path_variants_refused_without_transport_even_if_registered(self):
        bad=[None,1,'',URL+'?x=1',URL+'#x',URL+'?',URL+'#',URL+'/',URL+'/extra',
             URL.replace('manifest','../manifest'),URL.replace('manifest','a/manifest'),
             URL.replace('manifest','%6danifest'),URL.replace('manifest','%2e%2e/manifest'),
             URL.replace('manifest','..\\manifest'),URL.replace('manifest','bad:name'),
             URL.replace('manifest','bad name'),URL.replace('manifest','..manifest'),
             URL.replace(HASH,'A'*64),URL.replace(HASH,'a'*63),URL.replace('ograf','txt'),
             'http://127.0.0.1:1'+URL,'https://example.invalid'+URL,'//example.invalid'+URL,
             URL.replace('/library/','/api/v1/'),URL+'\n']
        for url in bad:
            with self.subTest(url=url),patch('urllib.request.OpenerDirector.open') as transport:
                reader=self.reader(urls={url})
                with self.assertRaises(ValueError):reader(url)
                transport.assert_not_called()

    def test_unimported_url_and_empty_import_set_refused(self):
        for urls in (set(),{URL.replace(HASH,'b'*64)}):
            with self.subTest(urls=urls),patch('urllib.request.OpenerDirector.open') as transport:
                with self.assertRaises(ValueError):self.reader(urls=urls)(URL)
                transport.assert_not_called()

    def test_bound_origin_refusals(self):
        for origin in ('https://127.0.0.1:1','http://example.invalid:1','http://192.0.2.1:1',
                       'http://127.0.0.1','http://unit@127.0.0.1:1','http://127.0.0.1:1/path',
                       'http://127.0.0.1:1?x','http://127.0.0.1:1#x'):
            with self.subTest(origin=origin),patch('urllib.request.OpenerDirector.open') as transport:
                with self.assertRaises(ValueError):self.reader(origin)
                transport.assert_not_called()

    def test_missing_reader_and_delegate(self):
        with self.assertRaisesRegex(ValueError,'manifest reader missing'):m.Control(Mock(),Mock()).manifest(URL)
        read=Mock(return_value={'id':'unit'});ctl=m.Control(Mock(),Mock(),read)
        self.assertEqual(ctl.manifest(URL),{'id':'unit'});read.assert_called_once_with(URL)

    def test_status_final_url_size_and_json_refusals(self):
        cases:list[dict[str,Any]]=[dict(status=300),dict(status=304),dict(status=404),dict(status=500),
               dict(url='http://127.0.0.1:2'+URL),dict(url='http://127.0.0.1:1'+URL+'?x'),
               dict(data=b'x'*(4*1024*1024+1)),dict(data=b'not json'),dict(data=b'[]'),dict(data=b'null'),dict(data=b'42'),dict(data=b'"unit"'),dict(data=b'\xff')]
        for case in cases:
            with self.subTest(case={k:(len(v) if k=='data' else v) for k,v in case.items()}):
                kwargs=dict(url='http://127.0.0.1:1'+URL);kwargs.update(case)
                with patch('urllib.request.OpenerDirector.open',return_value=Response(**kwargs)):
                    with self.assertRaises(ValueError):self.reader()(URL)
        with patch('urllib.request.OpenerDirector.open',side_effect=urllib.error.HTTPError('unused',403,'refused',Message(),None)):
            with self.assertRaises(ValueError):self.reader()(URL)

    def test_exact_four_mib_is_accepted(self):
        data=b'{"x":"'+b'a'*(4*1024*1024-8)+b'"}'
        self.assertEqual(len(data),4*1024*1024)
        with patch('urllib.request.OpenerDirector.open',return_value=Response(data,'http://127.0.0.1:1'+URL)):
            self.assertEqual(len(self.reader()(URL)['x']),4*1024*1024-8)

    def test_real_opener_refuses_every_redirect_without_second_request(self):
        # Exercise urllib's real redirect dispatch, not a mocked redirect result.
        for code in (300,301,302,303,304,305,307,308):
            hits=[]
            class Redirect(BaseHTTPRequestHandler):
                def do_GET(self):
                    hits.append(self.path);self.send_response(code if self.path==URL else 200)
                    self.send_header('Location','/landed');self.end_headers();self.wfile.write(b'{}')
                def log_message(self,format,*args):pass
            server=ThreadingHTTPServer(('127.0.0.1',0),Redirect)
            thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start()
            try:
                with self.subTest(code=code):
                    with self.assertRaises(ValueError):self.reader('http://127.0.0.1:'+str(server.server_port))(URL)
                    self.assertEqual(hits,[URL])
            finally:server.shutdown();server.server_close();thread.join()

    def test_real_refusal_resources_closed_under_warning_error(self):
        # Retain real objects so destructor timing cannot hide a leaked response.
        # The finally block only cleans up AFTER the deterministic closure asserts.
        for code in (300,304,305,403,404,500,301,302,303,307,308):
            hits=[];responses=[];errors=[];redirect_fps=[]
            class Refusal(BaseHTTPRequestHandler):
                def do_GET(self):
                    hits.append(self.path);self.send_response(code)
                    self.send_header('Location','/landed');self.end_headers();self.wfile.write(b'{}')
                def log_message(self,format,*args):pass
            original_response=http.client.HTTPConnection.getresponse
            original_error=urllib.error.HTTPError.__init__
            original_redirect=m._NoManifestRedirect.redirect_request
            def response(connection):
                value=original_response(connection);responses.append(value);return value
            def error(value,*args,**kwargs):
                original_error(value,*args,**kwargs);errors.append(value)
            def redirect(handler,request,fp,*args):
                redirect_fps.append(fp);return original_redirect(handler,request,fp,*args)
            server=ThreadingHTTPServer(('127.0.0.1',0),Refusal)
            thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start()
            try:
                with self.subTest(code=code),warnings.catch_warnings():
                    warnings.simplefilter('error',ResourceWarning)
                    with patch.object(http.client.HTTPConnection,'getresponse',response),patch.object(urllib.error.HTTPError,'__init__',error),patch.object(m._NoManifestRedirect,'redirect_request',redirect):
                        message='manifest redirect refused' if code in (301,302,303,307,308) else 'manifest HTTP read refused'
                        with self.assertRaisesRegex(ValueError,'^'+message+'$'):
                            self.reader('http://127.0.0.1:'+str(server.server_port))(URL)
                    self.assertEqual(hits,[URL])
                    self.assertEqual(len(responses),1)
                    self.assertEqual(len(errors),0 if redirect_fps else 1)
                    self.assertEqual(len(redirect_fps),1 if code in (301,302,303,307,308) else 0)
                    for value in errors:self.assertTrue(value.closed,'HTTPError response must be explicitly closed')
                    for value in responses+redirect_fps:self.assertTrue(value.closed,'HTTP response fp must be explicitly closed')
            finally:
                for value in errors+responses+redirect_fps:value.close()
                server.shutdown();server.server_close();thread.join()

    def test_real_opener_ignores_ambient_proxy(self):
        with http_source() as (origin,hits),http_source() as (proxy,proxy_hits):
            env={name:proxy for name in ('http_proxy','HTTP_PROXY','https_proxy','HTTPS_PROXY','all_proxy','ALL_PROXY')}
            env.update(no_proxy='',NO_PROXY='')
            with patch.dict(os.environ,env):
                # Negative control proves the same ambient environment really uses it.
                with urllib.request.build_opener().open(origin+URL,timeout=5) as response:response.read()
                self.assertEqual(len(proxy_hits),1);self.assertEqual(hits,[])
                self.assertEqual(self.reader(origin)(URL),{})
                self.assertEqual(hits,[URL]);self.assertEqual(len(proxy_hits),1)

    def test_engine_records_only_successful_import_and_binds_internal_origin(self):
        import identity_native
        pid=12345;public_port=1;private_port=2
        private='http://127.0.0.1:'+str(private_port)
        response=Response(b'{}',private+URL);child=Mock(pid=pid);child.poll.return_value=None
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);profile=root/'profile';profile.mkdir();out=root/'out';out.mkdir();seed=root/'seed';seed.mkdir()
            (profile/'engine.token').write_text('unit-only')
            def spawn(*args,**kwargs):
                kwargs['stdout'].write(('noplayout-renderer: program page '+private+'/host/renderer.html?unit\n').encode());kwargs['stdout'].flush();return child
            def http(request,**kwargs):
                if request.full_url.endswith('/api/v1/health'):return Response(json.dumps({'engine':{'pid':pid}}).encode())
                self.fail('API transport must never read the library')
            imported=dict(contentHash=HASH,manifestUrl=URL)
            done=Mock(returncode=0,stdout=json.dumps(imported).encode())
            with patch.object(m,'quiet'),patch.object(identity_native,'settings',return_value=public_port),patch.object(identity_native,'environment',return_value={}),patch.object(identity_native,'stop') as stop,patch('receiver_coverage.record'),patch.object(m.subprocess,'Popen',side_effect=spawn),patch.object(m.subprocess,'run',return_value=done) as run,patch('urllib.request.urlopen',side_effect=http),patch('urllib.request.OpenerDirector.open',return_value=response) as get:
                with m.engine(root/'binary',profile,root/'registry',out,seed) as (client,ctl):
                    self.assertIs(type(client),Client)
                    with self.assertRaises(ValueError):ctl.manifest(URL)
                    get.assert_not_called()
                    ctl('load','10',URL)
                    with self.assertRaises(ValueError):ctl.manifest(URL)
                    done.returncode=1
                    with self.assertRaises(ValueError):ctl('import',root/'archive.zip')
                    with self.assertRaises(ValueError):ctl.manifest(URL)
                    done.returncode=0
                    for wrong in (None,{},dict(contentHash='b'*64,manifestUrl=URL),dict(contentHash=HASH,manifestUrl=URL+'?x')):
                        done.stdout=json.dumps(wrong).encode();ctl('import',root/'archive.zip')
                        with self.assertRaises(ValueError):ctl.manifest(URL)
                    get.assert_not_called()
                    done.stdout=json.dumps(imported).encode();ctl('import',root/'archive.zip')
                    self.assertEqual(ctl.manifest(URL),{})
                    self.assertEqual(get.call_args.args[0].full_url,private+URL)
                    self.assertEqual(run.call_args.args[0][3],str(private_port))
                stop.assert_called_once_with(child)

if __name__=='__main__':unittest.main()
